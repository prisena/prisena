# SQLCipher master-password credential-store proof

Status: isolated feasibility validation, 2026-09-22. Synthetic data only.
The application workspace, its Cargo.lock, Keychain backend, settings schema,
native UI and Worker credential lifecycle are unchanged.

## Result

SQLCipher Community is a viable candidate for a user-owned master-password
store on the tested macOS arm64 host, but **do not adopt rusqlite's bundled
engine without checking its actual version**.

| Lane | Actual engine | Matrix | Unit tests | Decision |
| --- | --- | --- | --- | --- |
| `rusqlite 0.40.2` bundled feature | SQLCipher 4.14.0 / SQLite 3.51.3 | 14/15 pass; blocked rekey incorrectly reports success | 3 pass | Rejected for adoption |
| Same Rust dependency graph, pinned upstream static library | SQLCipher 4.19.0 / SQLite 3.53.4 | 15/15 pass | 3 pass | Feasible for a later application integration |

Both use the lockfile's statically linked OpenSSL 3.6.3. Runtime checks require
the expected cipher version, OpenSSL provider, active cipher status, actual
schema readability, PBKDF2-HMAC-SHA512 with 256,000 iterations, HMAC-SHA512,
4,096-byte pages, in-memory temporary storage and FULL synchronous mode.
The final spike also passes rustfmt and release all-target Clippy with warnings
denied. The checked-in reports' source hashes were verified against the final
tested Rust code, scripts, manifest and lockfile.

The blocked-rekey case opens two keyed connections and holds `BEGIN IMMEDIATE`
on one. The second connection attempts a password change. On 4.14.0 the adapter
reports success, but after both handles close an independent process still
opens with the old password and rejects the new one. On 4.19.0 the same attempt
reports failure and leaves the old password usable. This is an observed false
success, not an inferred concern from a changelog. The old lane intentionally
returns exit status 1 and records the failing case.

[Bundled evidence](results/bundled-macos-arm64.json),
[upstream evidence](results/upstream-macos-arm64.json),
[upstream release/fix](https://github.com/sqlcipher/sqlcipher/releases/tag/v4.19.0).

The release probe has an ad-hoc linker signature and no TeamIdentifier. Its
successful storage, reopen and rekey operations demonstrate that this mechanism
does not need an Apple developer identity. This is a native command-line proof,
not acceptance of a Tauri bundle, AppKit credential window or distribution.

## Scope of the matrix

- Empty and raw-key-shaped master passwords are rejected before file creation.
  SQLCipher's native key interface otherwise also accepts raw hexadecimal key
  syntax, which bypasses the passphrase KDF.
- A new bounded Binding is written and read exactly; duplicate insertions,
  invalid identifiers and oversize payloads cannot replace a record.
- Wrong-password opens and create-on-existing leave the bytes unchanged;
  opening an absent vault never creates a new empty one.
- New processes reopen committed data, reject the wrong password with an
  expected error exit rather than a crash, and check cryptographic/SQLite
  integrity. Passwords travel to fixtures only through standard-input pipes.
- Unkeyed access fails. A deliberately plaintext SQLite negative control is
  detected by the scanner and rejected by the keyed adapter.
- Header/data page tampering and truncation fail while preserving the files.
- The active WAL is scanned. A native backup into another keyed database is
  reopened in a fresh process and includes a row present only in the source
  WAL, so this does not merely copy the main file.
- Before killing an uncommitted writer, the harness proves dirty pages have
  spilled to the main file and scans the nonempty rollback journal. A new
  process recovers the old record. A separate kill after COMMIT preserves the
  new record. Neither process exits through a SQLite/Rust destructor.
- Successful rekey rejects the previous password and accepts the new one in
  separate processes; an older encrypted backup retains its original password.
- A blocked rekey must report failure and preserve the original password.
- Five independent-handle unlocks and durable inserts are timed. These are
  local samples with warm filesystem caches, not application-startup benchmarks.
- All remaining test database artifacts are scanned for long randomized
  credential/master-password sentinels in UTF-8 and UTF-16LE. Temporary fixture
  trees are removed after each normal run.

The library uses `sqlite3_key`/`sqlite3_rekey`, not password interpolation in
SQL. Error variants retain no native message, SQL, path or secret. Its diagnostic
connection escape hatch exists only for this destructive synthetic test suite.

## Reproduce

Run from this directory with Rust 1.94, the selected Xcode command-line tools,
Python 3, and network access for the initial downloads:

```sh
cargo fetch --locked
python3 verify.py bundled
python3 build_upstream.py > artifacts/upstream-build.json
python3 verify.py upstream
```

The first verification is expected to exit 1 on the bundled rekey defect;
inspect its report and continue to the upstream lane. All other matrix cases
and its unit tests should pass. Do not turn the overall bundled failure into a
successful adoption gate.

`build_upstream.py` downloads official tag `v4.19.0`, checks the archive SHA-256
and embedded Git commit, generates the amalgamation with the same source tree's
JimTCL, and builds a static library using the previously built vendored OpenSSL.
Source commit: `c4b275a47932888216bade83aff2bbc73df0ff85`.
Archive SHA-256:
`7075f96cbabe45b4ecfc2e6b1745a625f856f695b0827a5506ce9ed85b906aa0`.

The receipt at `target/upstream/build-receipt.json` supplies the exact Cargo
linked-library overrides. The root application graph and Cargo registry source
are never patched. The wrapper verifies the linked version at runtime so a
silent return to the old engine cannot pass. `verify.py` resets only its own
child-process library overrides and selects one consistent Xcode SDK, avoiding
the observed newer-CLT-SDK/older-linker mismatch without changing system settings.
It bounds build/test execution and kills the complete fixture process group if
a matrix exceeds its deadline.

Reports in `results/` include runtime settings, timings, safe signing fields,
binary size/hash and source hashes. Build/runtime logs, binaries, downloaded
source and native libraries remain ignored under `artifacts/` and `target/`.
The first dependency build in this session took 39.35 seconds; subsequent
recorded build times explicitly use existing cached artifacts. Binary size is
for the standalone Rust/OpenSSL probe, not incremental Prisena bundle growth.

## Remaining boundaries before adoption

- This run is Apple M4 Pro / macOS 27 arm64 only. Windows execution and native
  build packaging are untested; vendored OpenSSL adds C/MSVC/Perl build needs.
- The upstream helper uses the selected SDK version as its deployment target.
  It is a local feasibility recipe, not the shipping minimum-macOS build recipe.
- The proof does not implement secure descriptor-bound file ownership,
  multi-process ownership, hardlink/reparse-point defenses, an input UI, auto
  lock, crash-safe rekey policy or settings/credential migration. A bounded
  adapter and an encrypted database alone do not supply those guarantees.
- Closing a handle does not revoke secrets already copied to another native
  owner or Worker. Worker admission, cancellation/drain and late completions
  require separate application integration.
- SIGKILL verifies process-crash recovery, not actual power-loss durability.
  No deterministic disk-full/write/sync failure injection, memory-dump analysis
  or full security audit has been performed.
- Old backups remain decryptable with their old password. There is no forgotten
  password recovery and no claim of protection against a compromised live host.
- Preserve SQLCipher/OpenSSL/rusqlite notices when packaging. Community source
  builds require no SQLCipher commercial license token; commercial support and
  certified offerings are separate.

The next adoption decision should pin an accepted SQLCipher source/build graph
and record the replacement of ADR-0053's Keychain-only storage choice. Keep
non-secret settings and the existing Binding/Revision/staging/cleanup protocol.
