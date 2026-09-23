# Existing open-source credential vaults

Research date: 2026-09-22. This is a source review, not an adoption decision,
security certification, integration test, or change to the current Keychain backend.
The requested model is a user-owned master password, reusable from a self-built
application without a paid developer identity, with secrets remaining in native
Rust code and possible future Windows support.

Follow-up validation on 2026-09-22: the isolated
[SQLCipher proof](../../spikes/sqlcipher-credential-vault/README.md) found that
rusqlite 0.40.2 bundles SQLCipher 4.14.0, whose blocked-rekey operation can
incorrectly report success. The same 15-case matrix passes against pinned
upstream 4.19.0. This adds macOS arm64 synthetic evidence; it does not adopt a
backend or change the application. Historical source-review statements below
refer to the initial research stage.

## Comparison and recommendation

There are reusable implementations; inventing a new encrypted envelope is not
necessary to satisfy the master-password requirement. The recommendation below
is an engineering assessment for the next isolated proof of concept, not a claim
that a candidate is already integrated or accepted in Prisena.

| Candidate | Observed release | What can be reused | Recommendation |
| --- | --- | --- | --- |
| SQLCipher Community + rusqlite | SQLCipher stable 4.19.0 (2026-09-08); rusqlite 0.40.2 (2026-08-08) | Passphrase KDF, authenticated encrypted database pages, transactions, key changes, cross-platform format | First feasibility candidate when accepting a C/crypto-provider build dependency |
| `sos-vault` | 0.17.5 (2025-11-30) | Rust vault format, password unlock/lock, CRUD and password change | Rust-native shortlist; validate unstable API, maintenance and persistence guarantees |
| `keepass` / keepass-rs | 0.15.0 (2026-09-21) | KDBX file format, password keys, create/open/save and KeePass interoperability | Useful when interoperability is a product requirement; writer remains experimental |
| Tauri Stronghold | Plugin 2.3.2; core 2.1.0 | Native Store/procedures and encrypted snapshots | Not preferred: withdrawn maintainer recommendation and unclear future direction |
| `age` | 0.12.1 (2026-07-14) | Specified passphrase-encrypted file format using scrypt | File-encryption building block, not a credential store; Rust crate labels pre-1.0 beta/testing-only |
| `securestore` | 0.100.3 (2026-04-07) | Simple password-protected KV and cross-language file format | Lower priority: lock/rekey/lifetime and atomic replacement need substantial additional work |

Versions were checked using live registry metadata and/or published source
archives, rather than treating search-result versions as current. A Cargo
non-prerelease version does not override an upstream experimental/beta warning.
No candidate was installed, compiled or exercised against a real secret in this
research. Sources and limitations for each row follow below.

## SQLCipher Community: preferred feasibility candidate

SQLCipher supplies the encrypted database implementation rather than only
cryptographic primitives. Its published design uses AES-256-CBC with random
per-page IVs, per-page HMAC-SHA512 and a separate MAC key; its passphrase KDF is
PBKDF2-HMAC-SHA512 with a per-database random salt and a default 256,000 iterations.
That is its established format, not the earlier proposed Argon2id/XChaCha custom
envelope. The user requirement is a master password, not one particular KDF.
Do not silently add a separate custom key-wrapping format just to preserve that
earlier implementation idea.
[Official design](https://www.zetetic.net/sqlcipher/design/).

It supports password changes via `sqlite3_rekey`/`PRAGMA rekey`, which re-encrypts
the database. Keying a handle alone does not verify the password: an actual read
must succeed. `cipher_version` and the applicable encryption-status checks should
verify that the linked library is SQLCipher. Ordinary SQLite or an unkeyed
SQLCipher connection must never become a silent plaintext fallback. Prefer the
native key interface over constructing secret-bearing SQL strings, and keep
keys and credential query parameters out of tracing.
[Key, rekey and status APIs](https://www.zetetic.net/sqlcipher/sqlcipher-api/),
[unkeyed behavior](https://github.com/sqlcipher/sqlcipher/blob/v4.19.0/README.md#compatibility).

The Community Edition is available under a BSD-style license, including for
self-built applications; it requires attribution/notices. Commercial binaries,
private support and enterprise features are separate offerings and are not
required for the proposed Community source build. This records upstream license
information rather than offering a legal opinion. macOS, Windows and Linux are
declared targets, with compatible database files across platforms when the
format/settings agree.
[Community edition](https://www.zetetic.net/sqlcipher/community/),
[license](https://www.zetetic.net/sqlcipher/license/),
[platforms](https://www.zetetic.net/sqlcipher/about/).

Rust integration is available through MIT-licensed `rusqlite`, using
`bundled-sqlcipher` or `bundled-sqlcipher-vendored-openssl`. This embeds the engine;
it does not require a database server. It adds native C and crypto-provider build
requirements. Pin the actual `libsqlite3-sys` vendored SQLCipher source separately:
the newest upstream SQLCipher release is not necessarily what that crate bundles.
The observed stable SQLCipher release is 4.19.0; 5.0.0-beta is explicitly a
prerelease, so it is not the default candidate for an initial adoption.
[rusqlite build features](https://github.com/rusqlite/rusqlite#optional-features),
[rusqlite versions](https://crates.io/crates/rusqlite/versions),
[SQLCipher 4.19.0](https://github.com/sqlcipher/sqlcipher/releases/tag/v4.19.0),
[release metadata](https://api.github.com/repos/sqlcipher/sqlcipher/releases?per_page=3).

Remaining work includes a native vault owner, a small Binding-ID/payload schema,
safe admission and lock, correct durability configuration, backup/restore, and
the existing cross-store settings/credential protocol. All keyed connections,
statements and outstanding credential users need lifecycle coordination.
SQLCipher encrypts database and journal page data, but its documentation requires
disabling file-based temporary stores. Validate that build/runtime setting and
inspect synthetic-sentinel artifacts in the feasibility test. Do not copy a live
main database file as a complete backup while ignoring journal/WAL state.
[Temporary-file rules](https://www.zetetic.net/sqlcipher/design/#database-encryption-and-temporary-files).

This is the strongest shortlist candidate for reducing custom storage and
cryptography work, not a claim that all versions or Prisena's future integration
have passed an independent audit. Its SQLite foundation and available transactions
also do not make the separate settings JSON and credential database one atomic
transaction.

## sos-vault: the most directly shaped Rust-native candidate

The leaf `sos-vault` crate can be used without the complete synchronization and
account SDK. Published 0.17.5 source supplies `VaultBuilder` with password
credentials, `AccessPoint`/`SecretAccess` lock/unlock and CRUD, and a
`ChangePassword` builder. Its default cryptographic design is Argon2id and
AES-GCM-256, with XChaCha20-Poly1305 available. This is an existing vault
implementation, not just a collection of primitives.
[SDK guidance](https://docs.rs/sos-sdk/0.17.1/sos_sdk/),
[published vault package](https://crates.io/crates/sos-vault/0.17.5),
[published source](https://docs.rs/crate/sos-vault/0.17.5/source/),
[cryptography documentation](https://saveoursecrets.com/technical/cryptography/).

Password changes build a new vault by deriving a new key and re-encrypting its
records, retaining the original for caller-controlled rollback. The caller still
owns durable replacement and recovery. The lock operation clears the private key
held by its access owner; it cannot retract plaintext already returned or sent to
a Worker. The format/API includes password-manager data types and multiple SOS
crates, so inspect the minimal resolved dependency graph instead of importing all
of `sos-sdk`.
[Access and password-change source](https://docs.rs/crate/sos-vault/0.17.5/source/src/).

The libraries use MIT OR Apache-2.0; AGPL-3.0 applies to the server component,
which this local-only use does not require. The SDK advertises cross-platform
operation but API instability remains explicit. The published vault version is
0.17.5 dated 2025-11-30, distinct from umbrella `sos-sdk` 0.17.1 dated 2025-03-09.
The latest repository push could not be verified due to API rate limiting. No
independent public audit report was found in the reviewed primary sources;
absence from this bounded search is not proof none exists.
[License separation](https://github.com/saveoursecrets/sdk#license),
[registry versions](https://crates.io/crates/sos-vault/versions),
[SDK stability notice](https://docs.rs/sos-sdk/0.17.1/sos_sdk/),
[security page](https://saveoursecrets.com/technical/security/).

**Assessment:** worth a bounded prototype alongside SQLCipher when minimizing
native C dependencies matters. Do not yet equate its convenient API with a
validated production credential lifecycle or a maintenance guarantee.

## KDBX: reusable format with a writer-maturity caveat

The MIT-licensed `keepass` crate is at 0.15.0, published 2026-09-21, with Rust 1.89
declared. Cached docs pages returned older versions during this review; the live
registry index and published archive confirmed the current version. It provides
`Database::new/open/save` and `DatabaseKey::with_password`; no external KeePass
application or OS credential store is needed. Writing KDBX 4.1 requires the
opt-in `save_kdbx4` feature and remains explicitly experimental. A mature KDBX
specification does not establish maturity of every writer implementation.
[Live registry index](https://index.crates.io/ke/ep/keepass),
[published package](https://crates.io/crates/keepass/0.15.0),
[upstream README](https://github.com/sseemayer/keepass-rs),
[KDBX specification](https://keepass.info/help/kb/kdbx.html).

Password change is a complete save with a new DatabaseKey. Configure the KDF
explicitly: the reviewed defaults select Argon2d, not Argon2id. Published source
also warrants a strict native wrapper: DatabaseKey derives Debug over a stored
password String even though it zeroizes on drop, and the optional serialization
feature exposes protected field values. Opening reads the input to the end;
file-size, KDF, decompression/XML limits and atomic file replacement remain
application responsibilities. A generic Database/Entry must never become a
WebView DTO.
[Published source](https://docs.rs/crate/keepass/0.15.0/source/src/),
[key representation](https://github.com/sseemayer/keepass-rs/blob/master/src/key/mod.rs),
[config](https://github.com/sseemayer/keepass-rs/blob/master/src/config.rs).

The crate's security policy describes best-effort maintenance of the current
major version. No independent audit of keepass-rs was found in the reviewed
material; KeePass or KeePassXC audit claims must not be transferred to this Rust
implementation. `kdbx-rs` 0.5.2 is an alternative with GPL-3.0-or-later licensing,
but its own README reports no memory protection and did not present a stronger
fit. `kdbx4` is a reader and does not meet the write requirement.
[keepass-rs security policy](https://github.com/sseemayer/keepass-rs/blob/master/SECURITY.md),
[kdbx-rs](https://docs.rs/kdbx-rs/0.5.2/kdbx_rs/),
[kdbx4](https://docs.rs/kdbx4/0.5.1/kdbx4/).

## Other smaller choices

`age` 0.12.1 supplies a specified encrypted-file format and a direct
`Encryptor::with_user_passphrase` interface; its built-in password path uses
scrypt. It is MIT OR Apache-2.0, interoperable with the reference Go implementation,
and the project publishes macOS/Windows/Linux binaries. However, the Rust library
explicitly labels all pre-1.0 releases beta for testing. It provides neither
credential CRUD nor a vault lock/commit model. Re-encrypting bounded application
snapshots is possible, but application ownership and persistence remain to be
built. Do not claim an audit of another age implementation audits this Rust crate.
[age 0.12.1 documentation](https://docs.rs/age/0.12.1/age/),
[project/platforms/license](https://github.com/str4d/rage),
[format specification](https://age-encryption.org/v1),
[version metadata](https://crates.io/crates/age/versions).

`securestore` 0.100.3 (2026-04-07) is a simple password-protected KV with a
cross-language format. Published crate metadata says Apache-2.0 OR MIT; its
repository's license file is MIT. The published package includes the pure-Rust
`rustls` crypto-backend feature. The format uses PBKDF2-HMAC-SHA1 with 256,000
iterations, AES-128-CBC and HMAC-SHA1; those algorithm names alone do not establish
a practical break. More relevant integration gaps are the absence of public
lock/rekey methods, ordinary key arrays without an observed wiping implementation,
and `save_as` directly truncating the target rather than performing atomic
replacement. No independent audit was found in the reviewed primary material.
[API](https://docs.rs/securestore/0.100.3/securestore/struct.SecretsManager.html),
[published save/key source](https://docs.rs/securestore/0.100.3/src/securestore/lib.rs.html),
[format](https://github.com/neosmart/SecureStore#securestore-architecture),
[registry](https://crates.io/crates/securestore/versions).

## Stronghold: technically reusable, not the preferred new default

Tauri's Stronghold plugin has an appropriate broad shape: password-derived keys,
encrypted local snapshots, native Rust implementation, and declared macOS,
Windows and Linux support. Neither its snapshot/key API nor the
password KDF calls an OS credential service. That supports the inference that the
storage mechanism itself does not require a developer certificate; installation
and distribution signing remain separate. The wrapper is MIT OR Apache-2.0 and
the underlying `iota_stronghold` is Apache-2.0.
[Plugin manifest](https://github.com/tauri-apps/plugins-workspace/blob/stronghold-v2.3.2/plugins/stronghold/Cargo.toml),
[native wrapper](https://github.com/tauri-apps/plugins-workspace/blob/stronghold-v2.3.2/plugins/stronghold/src/stronghold.rs),
[core license](https://github.com/iotaledger/stronghold.rs/blob/iota-stronghold-v2.1.0/LICENSE).

### Maintenance evidence and its limits

Live GitHub/crates.io metadata distinguishes wrapper maintenance from the engine:

| Component | Observed release/state | Meaning |
| --- | --- | --- |
| `iota_stronghold` | Latest stable 2.1.0, 2024-05-13; not yanked | No newer engine package was found |
| Core repository | `archived: false`; `pushed_at: 2025-04-23` | Do not describe it as archived; recent repository `updated_at` is not code activity |
| `tauri-plugin-stronghold` | Stable 2.3.2, 2026-08-31 | The Tauri 2 wrapper is still published |
| `tauri-plugin-stronghold` | 3.0.0-alpha.1, 2026-09-21 | The actual v3 prerelease exists; release note only updates Tauri API compatibility |

[Core metadata](https://api.github.com/repos/iotaledger/stronghold.rs),
[core registry](https://crates.io/crates/iota_stronghold/versions),
[stable wrapper release](https://github.com/tauri-apps/plugins-workspace/releases/tag/stronghold-v2.3.2),
[v3 prerelease](https://github.com/tauri-apps/plugins-workspace/releases/tag/stronghold-v3.0.0-alpha.1).

An edited answer by Tauri maintainer FabianLars in the official project discussion
explicitly withdraws the Stronghold recommendation and says it will be deprecated
and removed in v3. The answer originally dates to 2023; that is not evidence that
the later edit was made in 2023. This guidance conflicts with the actual newly
published v3 alpha, so it establishes uncertainty about long-term direction,
not proof that v3 has already removed Stronghold. For a new default holding users'
credentials, clarify maintainer support before adoption.
[Maintainer discussion](https://github.com/orgs/tauri-apps/discussions/7846).

### Capabilities and integration mismatch

| Requirement | Verified source behavior |
| --- | --- |
| Password to key | Plugin 2.3.2 `with_argon2` calls `rust-argon2` 2's default, with a separately persisted 32-byte random salt. Version 2.1.0 of that KDF library defaults to Argon2id, 19 MiB, two passes, one lane, 32-byte output. Freeze and record parameters instead of depending on future defaults. |
| Rust-only load/save | Public native wrapper `Stronghold::new(path, key_bytes)` and `save()`, with direct core access through `inner()`/`Deref`. `new` expects an already derived 32-byte key, not a raw master password. |
| Ordinary credential CRUD | `Client::store()` provides insert/get/delete; values are ordinary `Vec<u8>` in memory and `get` clones them. Client Store state is included in encrypted snapshots. |
| Protected Vault | `ClientVault::write_secret` and cryptographic procedures, without a production direct read API; `read_secret` is explicitly test-only. This is distinct from readable Store. |
| Lock | Core `clear()` clears clients and in-memory snapshot state. The app must stop issuance, handle outstanding holders, and drop the separately held KeyProvider and any returned plaintext. Clearing the core alone is not proof of complete app lock. |
| Change master password | Core accepts a KeyProvider on every snapshot commit, so saving under a new derived key is possible. The small Tauri Rust wrapper stores its KeyProvider privately and exposes no dedicated transactional password-change API. Backup, salt replacement, reopen verification and crash consistency remain application work. |

[KDF implementation](https://github.com/tauri-apps/plugins-workspace/blob/stronghold-v2.3.2/plugins/stronghold/src/kdf.rs),
[KDF defaults](https://github.com/sru-systems/rust-argon2/blob/2.1.0/src/config.rs),
[wrapper](https://github.com/tauri-apps/plugins-workspace/blob/stronghold-v2.3.2/plugins/stronghold/src/stronghold.rs),
[Store implementation](https://github.com/iotaledger/stronghold.rs/blob/iota-stronghold-v2.1.0/client/src/types/store.rs),
[Vault implementation](https://github.com/iotaledger/stronghold.rs/blob/iota-stronghold-v2.1.0/client/src/types/vault.rs),
[snapshot/clear implementation](https://github.com/iotaledger/stronghold.rs/blob/iota-stronghold-v2.1.0/client/src/types/stronghold.rs).

The official introductory example reads credentials into JavaScript. Do not use
that integration for Prisena: either use the native API only, or preserve a narrow
native command surface with no generic Store access from the WebView. The plugin's
default permission set includes Store reads, Store writes and procedure execution.
Also, its simple KDF helper uses panicking file reads/writes and assumes exactly
32 salt bytes; it is not a ready-made recovery or bounded-file-input layer.
[Official usage and permissions](https://v2.tauri.app/plugin/stronghold/),
[KDF source](https://github.com/tauri-apps/plugins-workspace/blob/stronghold-v2.3.2/plugins/stronghold/src/kdf.rs).

### Security review evidence

The repository links a WithSecure statement dated 2022-05-04 for branch
`dev-refactor`, commit `eb07c4a4`. This establishes a historical reviewed revision;
it does not establish review of core 2.1.0, plugin 2.3.2, a readable Store used for
S3 credentials, or Prisena's integration. The statement's full findings were not
evaluated in this bounded review. No claim that the current complete stack is
audited or that all findings are resolved follows from its presence.
[Audit reference and pinned commit](https://github.com/iotaledger/stronghold.rs/tree/iota-stronghold-v2.1.0#security-audits),
[linked statement](https://github.com/iotaledger/stronghold.rs/blob/iota-stronghold-v2.1.0/2022-05-04-IOTA-Stronghold-statement-of-work-performed-1.pdf).

**Assessment:** it can supply encrypted storage without a paid developer account,
but it is not a turnkey credential manager. Uncertain maintenance direction,
Store-versus-Vault semantics, and app-owned transaction/lock/recovery behavior make
it a weaker first choice for a new Prisena default than its official-plugin status
initially suggests. This assessment is an engineering inference from the sources.

## Prisena integration and next evidence

An existing engine can eliminate custom cipher/envelope implementation; it cannot
own Prisena's application-specific permission and Session lifetime. Keep a native
adapter at the existing per-Binding add/read/delete seam. Add master-password
create/unlock/lock/change operations above it, with the password and storage key
remaining in the native host. Workers receive individual Job credentials only.
Preserve fresh-Binding staging, durable settings commit, determinate compensation,
cleanup obligations and late-result rejection. Locked/corrupt/unavailable storage
must not become plaintext fallback or automatic deletion.
[Current native seam](../../crates/prisena-core/src/connection_registry.rs:405),
[stage and commit](../../crates/prisena-core/src/connection_registry.rs:1181),
[Worker authority](../FORMAT_PLUGIN_NATIVE_INTERFACE.md#delegated-source-authority).

ADR-0053 currently selects direct Data Protection Keychain and excludes SQLite
and app-encrypted secret files. The user's newer master-password goal changes
that direction. Before implementation, record the exact replacement decision
and Source/cleanup schema migration; do not silently reinterpret existing
Keychain Bindings or rewrite the historical decision. Non-secret application
settings need not move to SQLCipher just because the credential backend does.
The current application remains macOS-only.
[Current ADR](../decisions/0053-persist-connections-and-issue-native-access-capabilities.md#decision),
[Credential Source](../../crates/prisena-core/src/application_settings.rs:504),
[cleanup representation](../../crates/prisena-core/src/application_settings.rs:540).

Recommended next proof of concept, still outside this research task:

1. Pin SQLCipher Community/rusqlite and minimal sos-vault graphs in separate
   isolated spikes; no real credentials or main application dependency changes.
2. Measure build portability, dependency/artifact size and unlock/write latency.
   Verify the actual SQLCipher engine/version and reject a plaintext/unkeyed path.
3. Exercise create, write, restart/reopen, wrong password, tamper/truncation,
   password change and recovery using synthetic sentinels. Verify backup and
   interrupted-write behavior rather than treating API return as durable success.
4. Exercise application lock admission and in-flight credential ownership through
   the same adapter; inspect logs, output files and WebView messages for sentinels.
5. Choose after that evidence. Prefer SQLCipher if mature transactional storage
   outweighs native dependencies; consider sos-vault if its Rust integration and
   lifecycle behavior justify its weaker stability/audit evidence.

The initial comparison added only documentation. The linked follow-up now adds
an isolated SQLCipher executable proof and macOS arm64 synthetic test results;
the SOS candidate has not been compiled or tested here. Neither establishes a
completed application backend migration, native credential UI acceptance,
Windows application support, distribution acceptance or complete security audit.
