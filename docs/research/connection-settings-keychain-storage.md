# Connection settings and macOS Keychain storage

Status: research snapshot, 2026-08-14; identity synchronized to ADR-0005 on
2026-08-15. Supports Wayfinder issues #131 and #132. Sources are limited to the
checked-in Tauri configuration, Tauri v2's official API/source, and Apple's
platform documentation.

## Decision summary

Persist the versioned, non-secret Application Settings Document under Tauri's
native `app_config_dir`. Persist each static credential as one macOS Keychain
generic-password item. The settings document contains only an opaque
Credential Binding ID and its source kind; it never contains an access key,
secret key, password, session token, refresh token, or a serialized secret
envelope.

This is a separation of storage responsibilities, not a claim that credentials
never exist in plaintext. Prisena must still hold credential bytes briefly in
process memory and pass them to Security.framework. It must keep them out of
the WebView, IPC DTOs, logs, errors, crash metadata, settings files, filenames,
and Keychain attributes.

## Exact settings location

The repository declares the Tauri identifier `app.prisena.desktop` in
`src-tauri/tauri.conf.json`. Tauri v2 defines
`app_config_dir()` as `config_dir() / bundle_identifier`; on macOS its
`config_dir()` is `$HOME/Library/Application Support`. Therefore the current
unsandboxed Prisena build resolves the directory to:

```text
$HOME/Library/Application Support/app.prisena.desktop/
```

For example, for user `alice` this is
`/Users/alice/Library/Application Support/app.prisena.desktop/`. Code must
obtain the `PathBuf` from `app.path().app_config_dir()` and must not construct
this path from a username. A future sandbox or bundle-identifier change can
change the resolved path. Tauri's `app_data_dir()` currently reaches the same
macOS base, but `app_config_dir()` is the semantically correct API for this
document. [Tauri `PathResolver::app_config_dir` source](https://docs.rs/tauri/2.11.5/src/tauri/path/desktop.rs.html#237-242),
[Tauri path API](https://v2.tauri.app/reference/javascript/api/namespacepath/#appconfigdir),
[Apple Application Support guidance](https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/FileSystemProgrammingGuide/MacOSXDirectories/MacOSXDirectories.html),
[Apple sandbox/unsandboxed location distinction](https://developer.apple.com/documentation/foundation/url/applicationsupportdirectory).

Use these fixed children of that one directory:

```text
application-settings.json
application-settings.backup.json
application-settings.lock
.<target-name>.tmp.<random-id>       # commit-only, never a recovery source
```

The primary, backup, lock, commit temporaries, and any preserved corrupt-file
artifact belong in this directory. In particular, commit temporaries must not
go in `/tmp` or `Caches`: colocating them with their target keeps replacement
on one filesystem, while Apple's secure-file guidance warns about shared
temporary directories and recommends exclusive creation. The backup is an
app-managed recovery copy, not settings history and not a credential backup.
[Apple secure temporary-file guidance](https://developer.apple.com/library/archive/documentation/Security/Conceptual/SecureCodingGuide/Articles/RaceConditions.html),
[Apple `open(2)` documentation for `O_EXCL` and `O_NOFOLLOW`](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/open.2.html).

Create the directory owner-only (`0700`) and every primary, backup, lock, and
temporary file owner-only (`0600`), using an owner-only creation mask as
defence in depth. Create random temporary files with exclusive creation, keep
the opened descriptor, reject symbolic links and unexpected file types or
owners, and check every write, permission, synchronization, and rename result.
Apple's guide explicitly recommends an owner-only `077` creation mask and
descriptor-based checks; these modes reduce exposure to other local users but
do not encrypt JSON or defend against processes already running as the same
user. Rename is not, by itself, proof of crash durability, so the eventual
implementation still needs file and directory synchronization plus native
fault-injection acceptance.

## JSON versus Keychain

| Application Settings JSON (non-secret) | Keychain `kSecValueData` (secret) |
| --- | --- |
| Connection ID and Connection Revision | access key ID / username when used as credential material |
| display name, endpoint URL, region | secret access key / password |
| addressing and transport/security policy | session, refresh, or bearer token |
| Mounted Root ID, bucket, prefix | any other provider secret needed to authenticate |
| `credentialBindingId` and Credential Source kind | a small versioned credential payload containing those fields |
| schema/document revision and cleanup tombstone | never Connection or Mount metadata needed to rebuild settings |

Apple describes a keychain item as secret data plus searchable, publicly
visible attributes. Therefore endpoint, remote account/access-key value,
Connection display name, and any secret must not be placed in `service`,
`account`, `label`, `description`, `comment`, or `generic`; all credential
material belongs in `kSecValueData`. A versioned JSON or binary envelope inside
`kSecValueData` is acceptable—the prohibition is against putting that envelope
in the Application Settings JSON. [Apple Keychain items](https://developer.apple.com/documentation/security/keychain-items),
[Apple item attribute keys](https://developer.apple.com/documentation/security/item-attribute-keys-and-values).

## Generic-password item contract

For every add, copy, update, and delete operation, use this mapping:

| Security.framework key | Value |
| --- | --- |
| `kSecClass` | `kSecClassGenericPassword` |
| `kSecUseDataProtectionKeychain` | `true` |
| `kSecAttrService` | fixed literal `app.prisena.connection-credential.v1` |
| `kSecAttrAccount` | the opaque `CredentialBindingId`, not a remote username or access key |
| `kSecAttrSynchronizable` | explicit `false` |
| `kSecAttrAccessible` | `kSecAttrAccessibleWhenUnlockedThisDeviceOnly` |
| `kSecAttrLabel` | optional fixed text such as `Prisena connection credential`; no endpoint or Connection name |
| `kSecValueData` | the complete, versioned credential-secret payload as bytes |

`service + account + synchronizable + access group` participate in a generic
password item's composite primary key, so `(service, CredentialBindingId,
false)` is the stable lookup identity. Do not use a user-editable Connection
name as `account`. Do not explicitly set an access group for this single-app
slice; the data-protection keychain defaults to the app's first access group.
The bundle is provisional, so both the service namespace and the code-signing
application identifier need an explicit migration decision before the bundle
identifier or signing team changes. A renamed or differently signed app must
not be assumed able to read the old items. [Apple generic-password attributes](https://developer.apple.com/documentation/security/ksecclassgenericpassword),
[Apple access-group rules](https://developer.apple.com/documentation/security/ksecattraccessgroup).

Apple recommends the data-protection keychain for new macOS SecItem code and
recommends passing `kSecUseDataProtectionKeychain = true` on all operations
unless legacy-keychain access is specifically required. That flag is also what
makes `kSecAttrAccessible` meaningful for a non-synchronizable item on macOS.
[Apple `kSecUseDataProtectionKeychain`](https://developer.apple.com/documentation/security/ksecusedataprotectionkeychain),
[TN3137: On Mac keychains](https://developer.apple.com/documentation/Technotes/tn3137-on-mac-keychains),
[Apple `kSecAttrAccessible`](https://developer.apple.com/documentation/security/ksecattraccessible).

## Synchronization, accessibility, and recovery

`kSecAttrSynchronizable = false` deliberately keeps credentials out of iCloud
Keychain. Apple says omission also behaves as false, but making it explicit
keeps add and lookup dictionaries aligned. A synchronizable item cannot use a
`ThisDeviceOnly` accessibility value, and updating or deleting a synchronizable
item affects its synchronized copies. [Apple `kSecAttrSynchronizable`](https://developer.apple.com/documentation/security/ksecattrsynchronizable).

`kSecAttrAccessibleWhenUnlockedThisDeviceOnly` fits this foreground macOS app:
the secret is available only while the device is unlocked and does not migrate
to another device. “This device only” must not be paraphrased as “never appears
in any backup”: Apple's broader accessibility guidance says such an item may be
restored to the same device, but not migrated when restoring onto another
device. [Apple accessibility guidance](https://developer.apple.com/documentation/security/restricting-keychain-item-accessibility),
[Apple `WhenUnlockedThisDeviceOnly`](https://developer.apple.com/documentation/security/ksecattraccessiblewhenunlockedthisdeviceonly).

Consequently, restoring `application-settings.json` from its same-installation
mirror does not itself restore credentials. For each referenced binding,
Prisena performs a metadata-only availability lookup without attempting remote
access. If the Keychain item is absent or inaccessible, the Connection remains
present but its Credential Binding is `unavailable`; its Roots are restored
only as unchecked specifications, and no operation may silently try anonymous
or different credentials. A portable metadata import accepts no local
Credential Binding identity at all: it mints fresh unavailable bindings and
requires explicit rebind, so imported text cannot select an existing Keychain
item.

Recovery is explicit: ask the user to re-enter or select a Credential Source,
stage a new Keychain item under a newly generated Credential Binding ID, then
durably commit a new Connection Revision that references it. Only after that
commit may cleanup of the old binding begin. If a live Session still holds the
old Connection Revision's access lease, deletion waits for its final lease;
a durable, non-authorizing cleanup tombstone lets startup finish deletion after
a crash. Never synthesize a secret from the JSON, use a Keychain orphan to
reconstruct a Connection, reuse a missing binding ID, or claim that settings
backup/import includes passwords.

## Security claim boundary

Apple states that Keychain Services stores small secrets in an encrypted
database and decrypts item data for authorized processes. Prisena can therefore
claim that static credential material is delegated to macOS Keychain and is not
stored in its settings JSON. It must not claim hardware-backed storage, Secure
Enclave protection, end-to-end secrecy, immunity from malware running as the
user, or that bytes never exist unencrypted in memory. [Apple Keychain
Services](https://developer.apple.com/documentation/security/keychain-services),
[Apple Keychain items](https://developer.apple.com/documentation/security/keychain-items).
