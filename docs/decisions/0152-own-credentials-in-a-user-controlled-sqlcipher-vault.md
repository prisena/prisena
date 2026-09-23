# Own credentials in a user-controlled SQLCipher vault

Status: accepted design, 2026-09-22. Implementation and acceptance are recorded
separately; this decision does not establish Windows or distribution support.

Prisena's owner selected a master-password vault so self-built applications can
save credentials without a developer signing identity. Use SQLCipher Community
4.19.0 with a pinned, locally built native dependency. The isolated proof rejected
rusqlite's bundled 4.14.0 after reproducing a false-success rekey. This replaces
ADR-0053's Data Protection Keychain storage choice, environment/profile sources
and the prohibition on application-encrypted credential storage. Preserve its
non-secret settings, native input, exact Binding/Revision, staging/compensation
and deferred cleanup contracts.

## Protection and user control

One process-wide vault serves all Windows. New saved credentials default to a
user master password. The owner explicitly chose an alternative fixed public
built-in key so reinstalling does not require a separate machine key file. This
alternative is ciphertext with weak protection: anyone who obtains the database
can decrypt it using the published key. Choosing it requires explicit native
confirmation, and the Connections interface keeps that warning visible. Never
describe it as equivalent to master-password protection, or silently select it
after an incorrect password or damaged file.

Master passwords and S3 access key, secret key, optional token and expiry are
entered in owner-Window AppKit sheets. No secret is an invoke/event DTO or React
state. The first explicit save/credential use asks for initialization/unlock;
ordinary local inspection does not. An unlocked master-password vault remains
available until manual lock or process exit. No inactivity timer is introduced.
The public-key mode unlocks automatically and does not offer a misleading lock.

Mode changes and password changes verify the current master password where
applicable, stage a verified replacement and preserve the last committed vault
on failure. Obsolete weak copies must be removed before reporting complete
protection. Forgotten-password reset is explicit: archive the old ciphertext,
start a new vault and require credentials to be re-entered. It does not recover
old secrets. Old user-owned backups keep their original password/key protection.

## Existing work and old configuration

The owner chose non-disruptive changes: lock, reset, password and protection-mode
changes deny or alter only subsequent credential acquisition. Already acquired
Job/host credentials continue their accepted work. Lock does not cancel tasks,
revoke a Connection Revision, recall copied bytes or promise full memory erasure.
An operation waiting to acquire credentials has not yet acquired that authority.
The UI states this distinction. Default-key mode needs no secret unlock step.

The only sources become `vaultStatic` and `anonymous`. Retire Keychain,
environment-only and Shared Static Profile resolvers. Upgrade old non-secret
Connections, Mounts and preferences to the new settings schema, mint missing
vault Bindings and require re-entry. Do not read, migrate or delete old Keychain
items or modify external AWS files. Legacy cleanup obligations are retired with
the old credential backend; new cleanup obligations target vault Bindings.

## Acceptance boundary

The vault module owns bounded records, private files, exclusive ownership,
authenticated engine/schema checks, durable replacement and safe status. The host
owns native sheets and the lifetime of already issued Generations. Neither a
successful database probe nor Browser Mock establishes native GUI acceptance.
Native self-built bundle checks, mode switching/restart/recovery, multi-window
status and no-secret WebView/log checks are required for the integrated claim.
macOS/Windows application signing remains separate from vault encryption.

## Dependency source (2026-09-22)

The owner selected a public organization fork to remove the native source copy
from the application repository. Maintain the reduced `libsqlite3-sys` adapter
in `prisena/rusqlite`, based on upstream rusqlite v0.40.2, and consume only that
package through an immutable Git commit in the root Cargo patch and lockfile.
Keep the published rusqlite package, exact native source, build restrictions and
runtime policy unchanged. The fork owns provenance, notices, source regeneration
and native consumer checks; the application retains vault and authority tests.
Removing the current source copy does not rewrite existing Git history. Return
to an official dependency only after it passes the same behavior and build gates.

See [the SQLCipher proof](../../spikes/sqlcipher-credential-vault/README.md).
