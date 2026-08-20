# macOS native credential entry and Keychain handoff

Status: research snapshot, 2026-08-14. This note refines the acquisition and
runtime-access side of [Connection settings and macOS Keychain storage](connection-settings-keychain-storage.md).

Implementation update, 2026-08-16: the Tauri shell now uses the documented
`NSAlert` accessory-view prototype for an owner-Window sheet and composes exact
Data Protection Keychain add/read/delete operations behind
`ConnectionAuthority`. Static secret fields never enter a command DTO; focused
MockRuntime tests reject them at deserialization. The custom product sheet,
signed-app Keychain behavior, focus/locked-session checks, and the complete
native sentinel audit remain acceptance work.
Sources are limited to Apple's documentation and Developer Technical Support,
Tauri's official documentation/source, the relevant Rust crate documentation,
and this repository's locked source graph.

## Recommendation

Collect static credentials in a short, window-modal AppKit sheet owned by the
Tauri host process. Use an ordinary `NSTextField` only for a value that the user
must be able to verify, such as an access-key ID, and use
`NSSecureTextField` for every secret access key, password, or optional session
token. Apple defines `NSSecureTextField` as a password-entry control that hides
typed text; that is display behavior, not a storage, logging, or memory-erasure
guarantee. [Apple `NSSecureTextField`](https://developer.apple.com/documentation/appkit/nssecuretextfield),
[Apple data-entry guidance](https://developer.apple.com/design/human-interface-guidelines/entering-data)

The credential bytes can go directly from the AppKit completion callback into
a Rust-only secret value and then into Security.framework. They do **not** need
to enter the WKWebView, JavaScript state, a Tauri command argument, a command
return value, or an emitted event. A WebView action may initiate the sheet with
only an opaque Connection/Revision reference, and it may receive only a
non-secret outcome and opaque Credential Binding ID.

Use the Keychain item contract already selected in the companion note:
data-protection generic-password item, explicit non-synchronizing storage,
`WhenUnlockedThisDeviceOnly`, fixed non-secret service, opaque binding ID as
account, default app access group, and the whole credential envelope in
`kSecValueData`. Do not add `userPresence` for the baseline static-credential
flow: it would convert ordinary reads into authentication operations. If a
future high-assurance mode adds it, make that an explicit per-binding policy
with a user-visible prompt contract.

Run AppKit work on the main thread and run every blocking `SecItem*` call away
from it. Automatic/startup reads must explicitly disallow authentication UI and
treat a locked or otherwise inaccessible item as temporarily unavailable. A
read failure must never trigger deletion.

## Repository facts

- Prisena is currently a macOS-only Tauri application. The lock resolves Tauri
  2.11.5, `tauri-plugin-dialog` 2.7.2, `objc2` 0.6.4,
  `objc2-app-kit` 0.3.2, `security-framework` 3.7.0, and `zeroize` 1.9.0.
  [Cargo.lock](../../Cargo.lock)
- The shell directly depends only on Tauri, the dialog plugin, Serde, Tokio,
  and `prisena-core`; AppKit, Security.framework, and zeroization crates are
  currently transitive dependencies and must not be treated as declared API
  dependencies. [`src-tauri/Cargo.toml`](../../src-tauri/Cargo.toml)
- The resolved `security-framework` feature graph enables its default
  `OSX_10_14` feature, not `OSX_10_15`. In version 3.7.0,
  `PasswordOptions::use_protected_keychain` is compiled only with
  `OSX_10_15`, so the current transitive instance cannot express the required
  data-protection-keychain choice through that method. Verify with
  `cargo tree --locked -e features -i security-framework@3.7.0`.
  [`PasswordOptions` source](https://docs.rs/security-framework/3.7.0/src/security_framework/passwords_options.rs.html)
- The current dialog plugin exposes file selectors and message/ask/confirm
  dialogs, but no text-entry or password-entry dialog. It cannot implement the
  credential sheet by itself. [Tauri dialog plugin](https://v2.tauri.app/plugin/dialog/)
- Tauri exposes the native macOS `NSWindow` handle and a
  `run_on_main_thread` dispatcher on `WebviewWindow`, which is enough for a
  macOS-only adapter to attach an AppKit sheet without modifying WKWebView
  content. [Tauri `WebviewWindow`](https://docs.rs/tauri/2.11.5/x86_64-apple-darwin/tauri/webview/struct.WebviewWindow.html)
- At research time Prisena registered only inspection/workspace commands and
  had no credential-entry or Keychain implementation. The implementation
  update above supersedes that inventory; its Tauri CSP remains `null`, which
  keeps a WebView credential form outside the accepted security posture.
  [`src-tauri/src/lib.rs`](../../src-tauri/src/lib.rs),
  [`src-tauri/tauri.conf.json`](../../src-tauri/tauri.conf.json)

## Input and sheet options

| Option | Fit | Decision |
| --- | --- | --- |
| HTML password inputs in React/WKWebView | Easy to style, but every keystroke is WebView/DOM state and submission is a Tauri IPC payload. Tauri treats the WebView and Rust core as separate trust groups bridged by IPC. [Tauri security model](https://v2.tauri.app/security/) | Reject for persisted static credentials if Prisena keeps the stated “no secrets in WebView or IPC DTOs” boundary. |
| `tauri-plugin-dialog` | Native, already installed, but its official API has file and message/choice dialogs only. | Not capable of credential input. |
| `NSAlert` with an `accessoryView` containing labeled AppKit fields | `NSAlert` can run as a sheet and Apple explicitly supports a custom accessory view. It is suitable for a very small form. [Apple `NSAlert`](https://developer.apple.com/documentation/appkit/nsalert), [Apple `accessoryView`](https://developer.apple.com/documentation/appkit/nsalert/accessoryview) | Viable prototype for access key + secret, provided layout, keyboard order, validation, cancellation, and accessibility pass native testing. |
| Custom AppKit `NSWindow` presented with `beginSheet` | Gives full form layout, inline validation, optional session-token field, and explicit Save/Cancel behavior. Apple describes a sheet as a scoped task attached to the current context; `beginSheet` returns control while keeping the parent document-modal. [Apple sheets guidance](https://developer.apple.com/design/human-interface-guidelines/sheets), [Apple `NSWindow.beginSheet`](https://developer.apple.com/documentation/appkit/nswindow/beginsheet(_:completionhandler:)) | Recommended product path. Keep it short and permit cancellation. |

`NSSecureTextField` only establishes the native masked-entry behavior. Do not
claim that it eliminates screenshots, accessibility exposure, Objective-C
string copies, process-memory exposure, pasteboard risk outside the control, or
malware running as the user. Do not prepopulate a secret field. Clear all
fields immediately on Cancel and immediately after extracting a successful
submission, then release the sheet.

## Direct AppKit-to-Rust handoff

Tauri's native-window and main-thread APIs make this sequence possible:

```text
WKWebView -- opaque request only --> Rust Tauri adapter
                                     |
                                     | run_on_main_thread + ns_window
                                     v
                              AppKit credential sheet
                                     |
                                     | native completion callback
                                     v
                         Rust-only, redacted secret wrapper
                                     |
                                     | worker thread; SecItemAdd/Update
                                     v
                              macOS data-protection Keychain

WKWebView <-- opaque binding/outcome only -- Rust connection workflow
```

This is an implementation inference from the two native Tauri APIs and AppKit's
completion-handler sheet API, not a built-in Tauri credential-dialog feature.
Construct and access AppKit objects only on the main thread. Do not retain a raw
`NSWindow` pointer across arbitrary async work, and do not block the main thread
waiting for a channel whose sender is an AppKit completion handler.

After Save, the native callback reads each field once into an owned Rust secret
wrapper, clears the controls, and sends ownership to a worker. The worker
validates bounds/encoding, calls Keychain Services, and erases its owned buffers
on drop. Apple explicitly warns that `SecItemCopyMatching`, `SecItemUpdate`, and
`SecItemDelete` block the calling thread and recommends a background queue or
async function. [Apple `SecItemCopyMatching`](https://developer.apple.com/documentation/security/secitemcopymatching(_:_:)),
[Apple `SecItemUpdate`](https://developer.apple.com/documentation/security/secitemupdate(_:_:)),
[Apple `SecItemDelete`](https://developer.apple.com/documentation/security/secitemdelete(_:))

Tauri command arguments are deserialized from frontend payloads and return
values are serialized back to the frontend, normally as JSON. Therefore a
command such as `save_credential(secret: String)` or a return type containing
credential material would put the secret across the IPC trust boundary even if
the Rust function stores it immediately. [Tauri: Calling Rust from the
frontend](https://v2.tauri.app/develop/calling-rust/)

## Exact Keychain item and identity

Use the same identity selectors on add, copy, update, and delete. Add the
operation-specific keys only where the SecItem API permits them:

| Security.framework key | Value and operation |
| --- | --- |
| `kSecClass` | `kSecClassGenericPassword`; identity selector on every operation |
| `kSecUseDataProtectionKeychain` | explicit `true` on every operation; Apple strongly recommends this modern implementation on macOS |
| `kSecAttrService` | fixed literal `app.prisena.connection-credential.v1`; identity selector, never endpoint, account, or display name |
| `kSecAttrAccount` | opaque random `CredentialBindingId`; identity selector, never an access-key ID or username |
| `kSecAttrSynchronizable` | explicit `false` on every operation; identity selector and no iCloud Keychain synchronization |
| `kSecAttrAccessible` | `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`; set when adding the item, not as a lookup selector or routine update |
| `kSecAttrAccessGroup` | omit for this one-app slice so the app's default group is used |
| `kSecValueData` | bounded, versioned credential payload on add; the sole value in the update dictionary; requested with `kSecReturnData` on an actual secret read |

Apple defines `service`, `account`, synchronization state, and access group as
the composite primary key for a generic-password item. Adding the same identity
again returns `errSecDuplicateItem`. The opaque binding is therefore stable and
lookup-safe without exposing remote identity in publicly visible attributes.
[Apple `kSecClassGenericPassword`](https://developer.apple.com/documentation/security/ksecclassgenericpassword),
[Apple Keychain items](https://developer.apple.com/documentation/security/keychain-items)

On macOS, `kSecAttrAccessible` and access-group semantics apply to this item
because every query explicitly chooses the data-protection keychain. Apple
recommends setting `kSecUseDataProtectionKeychain = true` for all operations;
TN3137 explains that this implementation uses signing-entitlement-derived
access groups rather than the legacy file-keychain ACL model.
[Apple `kSecUseDataProtectionKeychain`](https://developer.apple.com/documentation/security/ksecusedataprotectionkeychain),
[TN3137](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains)

Explicit `kSecAttrSynchronizable = false` prevents iCloud synchronization.
Apple also forbids combining a synchronizable item with a `ThisDeviceOnly`
accessibility class. `WhenUnlockedThisDeviceOnly` is appropriate for this
foreground application: data is available only while unlocked and does not
migrate to a different device. [Apple `kSecAttrSynchronizable`](https://developer.apple.com/documentation/security/ksecattrsynchronizable),
[Apple `WhenUnlockedThisDeviceOnly`](https://developer.apple.com/documentation/security/ksecattraccessiblewhenunlockedthisdeviceonly)

The app's default data-protection access group derives from its signed
application identifier. The current bundle identifier and service namespace
are provisional; changing bundle ID, signing team, access-group entitlements,
or service namespace requires an explicit credential migration decision.
[Apple `kSecAttrAccessGroup`](https://developer.apple.com/documentation/security/ksecattraccessgroup),
[Apple keychain sharing](https://developer.apple.com/documentation/security/sharing-access-to-keychain-items-among-a-collection-of-apps)

## Authentication prompts and background reads

“Background” has two distinct meanings:

1. Apple recommends an off-main-thread queue because `SecItem*` calls block.
   Moving a call to a worker thread does **not** suppress authentication UI.
2. An automatic operation while Prisena is inactive, starting up, or otherwise
   unable to present UI must be deliberately noninteractive.

If `kSecUseAuthenticationUI` is omitted, Apple says the default is
`kSecUseAuthenticationUIAllow`. If an item requires authentication and no
`kSecUseAuthenticationContext` is supplied, Keychain Services creates a
one-use `LAContext` and can authenticate interactively. A background queue is
therefore not proof that a read cannot prompt. [Apple
`kSecUseAuthenticationUI`](https://developer.apple.com/documentation/security/ksecuseauthenticationui),
[Apple `kSecUseAuthenticationContext`](https://developer.apple.com/documentation/security/ksecuseauthenticationcontext)

For every automatic exact-binding read, provide an `LAContext` with
`interactionNotAllowed = true`. If authentication or unavailable key material
would require UI, return a typed unavailable/locked result instead of showing
a system prompt. The older `kSecUseAuthenticationUIFail` value expresses the
same intent but Apple deprecates it in favor of `LAContext`.
[Apple `LAContext.interactionNotAllowed`](https://developer.apple.com/documentation/localauthentication/lacontext/interactionnotallowed),
[Apple `kSecUseAuthenticationUIFail`](https://developer.apple.com/documentation/security/ksecuseauthenticationuifail)

Do not use `kSecUseAuthenticationUISkip` for an exact binding lookup: Apple
defines it to silently skip items requiring authentication, so it can collapse
“present but needs authentication” into an apparent no-match. It is useful for
noninteractive enumeration, not for deciding that a credential should be
rebound or deleted. [Apple `kSecUseAuthenticationUISkip`](https://developer.apple.com/documentation/security/ksecuseauthenticationuiskip)

The baseline item has no `SecAccessControl` user-presence constraint, so an
authorized app reading it while the device is unlocked has no designed
per-read Touch ID/passcode step. Apple's common Keychain flow explicitly
describes later reads as avoiding user interaction. Adding `userPresence`
would require biometry or passcode; if that policy is ever added, interactive
reads need an explicit user action, localized reason, cancellation handling,
and an authenticated `LAContext`. [Apple: Using the Keychain to manage user
secrets](https://developer.apple.com/documentation/security/using-the-keychain-to-manage-user-secrets),
[Apple `userPresence`](https://developer.apple.com/documentation/security/secaccesscontrolcreateflags/userpresence),
[Apple accessibility restrictions](https://developer.apple.com/documentation/security/restricting-keychain-item-accessibility)

## Locked Keychain and error semantics

Apple DTS documents the data-protection behavior precisely: when protected key
material is unavailable, copy, add, and update fail with
`errSecInteractionNotAllowed`; delete can still succeed because it does not
need to decrypt the item. It specifically warns against deleting a credential
after a failed background read. A query that accidentally fans out to both
macOS keychain implementations can also obscure the locked result with
`errSecItemNotFound`, another reason to set
`kSecUseDataProtectionKeychain = true` on every operation. [Apple DTS:
SecItem pitfalls and best practices](https://developer.apple.com/forums/thread/724013)

Map OSStatus values to non-secret domain outcomes rather than stringifying the
query or secret value:

| OSStatus | Prisena outcome |
| --- | --- |
| `errSecSuccess` | requested operation completed |
| `errSecItemNotFound` | binding absent; keep Connection metadata and require explicit rebind |
| `errSecInteractionNotAllowed` / `errSecInteractionRequired` | temporarily unavailable or interactive authentication required; no deletion and no anonymous fallback |
| `errSecUserCanceled` | canceled; preserve prior binding and settings |
| `errSecAuthFailed` | authentication denied; preserve prior binding |
| `errSecMissingEntitlement` | packaging/signing configuration error, not a bad remote credential |
| `errSecDuplicateItem` | identity collision/race; resolve with exact update or a fresh binding ID |

Apple's result-code reference distinguishes these statuses. Do not flatten them
into “credential missing” or “invalid password.” [Apple Security Framework
result codes](https://developer.apple.com/documentation/security/security-framework-result-codes)

A startup “presence” query that returns only attributes does not prove that
`kSecValueData` is currently decryptable. Either report that weaker state as
`stored, usability unknown`, or perform a bounded noninteractive data read and
immediately erase the returned bytes. Never label an attribute-only match as a
validated or usable credential.

## Update, delete, and cross-store atomicity

Update an existing binding with one exact `SecItemUpdate` call whose update
dictionary contains only `kSecValueData`. Apple documents that it updates all
matching items, and Apple DTS states that the call is atomic from the caller's
perspective. The exact composite-key query ensures at most one item matches.
Do not implement update as delete-then-add: it creates an absence window,
changes persistent identity, and can permanently erase a credential when the
subsequent add fails. [Apple `SecItemUpdate`](https://developer.apple.com/documentation/security/secitemupdate(_:_:)),
[Apple DTS guidance](https://developer.apple.com/forums/thread/724013)

`SecItemDelete` deletes every match by default and returns only a status. Always
include class, data-protection selection, fixed service, opaque account, and
explicit non-synchronizing state. Treat `errSecItemNotFound` as idempotent
cleanup success. Apple does not document a transaction spanning Keychain,
Prisena's settings JSON, and remote validation, so do not claim one.
[Apple: Updating and deleting Keychain items](https://developer.apple.com/documentation/security/updating-and-deleting-keychain-items),
[Apple `SecItemDelete`](https://developer.apple.com/documentation/security/secitemdelete(_:))

For a Connection rebind or credential rotation:

1. Generate a fresh Credential Binding ID and add the new Keychain item.
2. Durably commit a new Connection Revision that references the new binding.
3. Only then schedule deletion of the old binding; preserve the existing
   cleanup tombstone/lease rules from the companion note.

The handoff/Apply transaction performs no remote validation. A later explicit
Mounted Root Check or Bucket Discovery may exercise the committed Revision;
Connection Check remains local construction only under #132.

If the process fails between steps, startup reconciliation can remove an
unreferenced staged item or finish a tombstoned deletion without losing the
last settings-referenced credential. In-place secret correction under an
unchanged binding can use `SecItemUpdate`; identity/policy changes should use a
new binding and the staged sequence.

## Redaction, `Debug`, and memory limits

Create a private Rust secret type at the AppKit boundary with these properties:

- no `serde::Serialize` or `serde::Deserialize` implementation;
- no derived `Debug`, and either no `Display` or a constant redacted
  implementation;
- no routine `Clone`; borrow secret bytes into signers/clients;
- zeroize owned buffers on drop and explicitly clear temporary AppKit fields;
- error variants contain only operation, binding reference, and typed status,
  never field values, `CFDictionary`, `CFData`, HTTP authorization headers, or
  provider error bodies that can echo credentials.

Rust's derived `Debug` prints every struct field's name and `Debug` value, so a
plain secret-bearing `String`/`Vec<u8>` inside `#[derive(Debug)]` is a logging
leak waiting to happen. [Rust `Debug`](https://doc.rust-lang.org/std/fmt/trait.Debug.html)
Tauri also serializes command results and errors to the frontend, which is why
secret-domain errors must never serialize underlying values. [Tauri command
returns](https://v2.tauri.app/develop/calling-rust/#returning-data)

The locked `security-framework` crate requires special care: its high-level
password read returns a plain `Vec<u8>`, and the `Debug` implementation for
`SearchResult::Data` prints the byte buffer. Never log either value. Its
`PasswordOptions` can choose the protected keychain only when the
`OSX_10_15` feature is explicitly enabled; a lower-level audited SecItem
dictionary may still be needed to express noninteractive `LAContext` behavior
without silently skipping an item. [`security-framework` password source](https://docs.rs/security-framework/3.7.0/src/security_framework/passwords.rs.html),
[`SearchResult` source](https://docs.rs/security-framework/3.7.0/src/security_framework/item.rs.html)

`zeroize` can prevent an owned Rust buffer's clearing write from being
optimized away, but its own documentation warns that moves, reallocations,
stack spills, and earlier copies may remain. An AppKit field and NSString-to-
Rust conversion necessarily create memory outside the wrapper's ownership.
Accordingly, Prisena may claim short lifetime, redacted representations, and
best-effort owned-buffer erasure; it must not claim that plaintext never
exists in memory. [RustCrypto `zeroize` 1.9.0](https://docs.rs/zeroize/1.9.0/zeroize/)

Transitive crates are not a security API commitment. A later implementation
should add reviewed, version-pinned direct dependencies for the bindings it
uses—likely `objc2`/`objc2-app-kit`, `security-framework` plus any required
low-level Security/LocalAuthentication binding, and `zeroize`—with only the
features required by this macOS adapter.

## Acceptance matrix

The AppKit presenter and Keychain store should be separate small interfaces so
pure tests can substitute a fake presenter/store. The real behavior still
requires an opt-in, signed macOS integration test and native WKWebView manual
acceptance.

| Case | Required observation |
| --- | --- |
| Save valid static credentials | Sheet is attached to the Prisena window; secret fields are masked; Keychain contains exactly one item under the opaque binding; WebView receives only the opaque result. |
| Cancel at any point | No Keychain or settings mutation; fields are cleared/released; previous binding remains active. |
| Sentinel leakage test | A unique test secret is absent from DOM state, Tauri invoke/event payload captures, frontend console, Rust logs, panic text, settings JSON/backup, Keychain attributes, and test artifacts. |
| Ordinary unlocked reuse | Noninteractive worker-thread read succeeds without a Touch ID/passcode or legacy Keychain ACL prompt. |
| Locked/unavailable protected data | Read returns typed unavailable/`errSecInteractionNotAllowed`; no item is deleted, no settings are rewritten, and retry after unlock succeeds. |
| Explicit high-assurance item, if later supported | Automatic read never prompts; explicit user action can present one localized system-authentication flow; Cancel preserves state. |
| In-place secret correction | `SecItemUpdate` replaces data under the same binding and no delete/add gap is observable. |
| Rebind fault injection | Crashes after stage, validation, settings commit, and cleanup each recover without losing the last referenced credential. |
| Signing/bundle mismatch | Report a local access/entitlement problem; never present it as remote authentication failure and never auto-delete the item. |
| Duplicate/racing save | At most one item exists for the composite identity; the older committed binding remains usable unless the new revision commits. |

Use a random test service namespace and exact binding IDs for destructive
integration cleanup. Verify state through `SecItem` calls rather than assuming
Keychain Access is immediately current; TN3137 notes that Keychain Access can
lag changes made by other apps. Do not make these tests part of an unattended
suite that can prompt in the user's login session.

## Decision boundary

This design keeps the credential acquisition, storage, and prompt policy in a
macOS-native adapter under the Tauri shell. The frontend sees only connection
metadata and opaque lifecycle results. A future cross-platform credential
store, biometric policy, helper/daemon, or shared access group is a new product
and security decision; none should be implied by this macOS-only prototype
research.
