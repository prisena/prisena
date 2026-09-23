# Prisena credential vault

Shell-free storage for one application-wide credential vault, backed by the
SQLCipher Community 4.19.0 / OpenSSL 3.6.3 source build pinned to an immutable
commit in the public [prisena/rusqlite](https://github.com/prisena/rusqlite) fork. The
native shell owns password entry and confirmation. It serializes this synchronous
owner through a mutex on a blocking executor; the WebView receives status only.

`VaultOwner::open` takes an existing application's private child-directory path
and creates that final directory if missing. The application settings parent
must already exist. One lifetime file lock rejects a second owner. Unix paths
require the current user, a private directory, regular single-link private files,
and no symlinks; SQLite itself also opens with `SQLITE_OPEN_NOFOLLOW`. A retained
descriptor detects replacement of an open database. Windows filesystem/ACL and
native GUI acceptance is still required before claiming Windows support.

## Protection and lifecycle

- `initialize(Some(password))` defaults to master-password protection. A restart
  begins locked, and `unlock` authenticates every encrypted page and the exact
  owned schema before publishing a live handle. The shell enforces its minimum
  password policy; storage rejects empty, oversized, public-default and raw-key
  BLOB-shaped passwords. Password bytes never become SQL text.
- `initialize(None)` deliberately uses the public `DEFAULT_KEY`. Anybody who
  obtains the database can decrypt it using the source code. There is no device
  key file, certification, OS keychain, or effective security lock in this mode.
- `lock` drops the keyed connection and stops new reads. Existing callers'
  zeroizing credential copies and already-running tasks keep their own lifetime.
- `change_password` and `use_default_key` authenticate the current master password
  even when unlocked. `enable_master_password` upgrades the public-default mode.
  These operations create a newly keyed database, copy records in one transaction,
  close/sync/reopen it, authenticate it, and atomically publish its manifest.
  They do not depend on in-place `sqlite3_rekey` succeeding.
- Successful transitions remove the replaced database after durable publication.
  A crash or cleanup failure may leave weaker old/staging files. Status exposes
  `cleanupRequired`; callers must not claim complete stronger protection until
  cleanup succeeds. Unlock and `retry_cleanup` retry only after authenticating the
  current file. User-owned external backups cannot be erased by this mechanism.
- `reset` explicitly archives the old encrypted database and any unselected
  transition files, then creates an empty vault. It does not require the forgotten password and cannot recover old
  credentials. Existing Binding identities then read as missing and need fresh
  credential entry. An archived default-key database remains weakly protected.

The non-secret `current.json` identifies a random database name, mode and
predecessor cleanup policy. The encrypted database authenticates the complete
manifest, so changing its mode, identity or cleanup policy cannot authorize
reads or deletions. Each operation also compares the disk manifest with the
owner's accepted manifest. External edits stop the live owner rather than being
overwritten. A locked reset cannot authenticate old cleanup instructions and
therefore archives every unselected old database instead of deleting it. A missing/invalid manifest
beside existing data is an error, never an instruction to initialize. Failure
after manifest replacement but before directory fsync freezes the owner until
disk reload, rather than guessing which state survived. A cleanup directory-sync
failure keeps `cleanupRequired` set even when the old pathname was already
unlinked, until a successful retry. Replaying a complete older authenticated
vault and manifest is not prevented by this local format; it has no external
trusted monotonic counter.

## Bounds and storage

Version 1 has exact `STRICT` tables, opaque Binding IDs of at most 128 ASCII
bytes, up to 4,096 credential payloads of 64 KiB each, a 512 MiB database bound
and a 2 KiB manifest bound. The mode manifest holds no password or business
credential. SQLite uses DELETE rollback journals, full synchronous writes,
memory-only temporary storage, secure deletion and cipher memory security.
Existing WAL/SHM files are rejected. The live handle verifies 4,096-byte cipher
pages, 256,000 PBKDF2-HMAC-SHA512 iterations, HMAC-SHA512 authentication, active
cipher memory security, SQLite full synchronous mode, disabled trusted schema,
secure deletion, memory temporary storage and the compiled-out extension loader.
Unknown or different settings fail closed. Error values carry no underlying SQL,
filesystem paths or secret values. This protects stored credentials; it is not
a defense against an already-compromised process or a malicious local user
with the same account and live process access.

Run the focused gate from the repository root:

```sh
cargo test -p prisena-credential-vault --locked --offline
cargo clippy -p prisena-credential-vault --all-targets --locked --offline -- -D warnings
cargo fmt -p prisena-credential-vault --check
```

Tests cover on-disk ciphertext, master/default restart, wrong-password/tamper
immutability, both mode transitions, master rotation, reset archives, weak
staging cleanup after interruption, interrupted archive journal recovery, failed
staging preservation, same-process job copies surviving lock, ownership/path
replacement rejection, exact schema admission and the SQLCipher 4.19 blocked
native-rekey regression originally found by the isolated spike.

## Verified local build evidence

On 2026-09-22 the integrated crate passed 23 tests, all-target Clippy with warnings
denied, and formatting checks on macOS arm64. This includes deterministic
failpoints after manifest rename and after cleanup unlinks, plus rejected live
manifest edits and tampered encrypted cleanup metadata. These are storage-layer
checks; they do not replace native password-entry or application lifecycle QA.

The actual test executable is linker ad-hoc signed with no TeamIdentifier.
`otool -L` lists only `/usr/lib/libiconv.2.dylib` and `/usr/lib/libSystem.B.dylib`:
SQLCipher and OpenSSL are statically linked, with no system SQLite or separately
installed crypto library. `vtool -show-build` reports macOS minimum deployment
11.0 and SDK 26.4 for this executable. That load-command value is not a claim
that Prisena or this vault was tested on macOS 11.0. The acceptance machine uses
the current developer toolchain; no Windows lane was run.
