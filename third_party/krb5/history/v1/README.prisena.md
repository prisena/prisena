# Controlled pure Rust Kerberos source candidate

This directory retains all143 files of the complete published `krb5-1.0.0.crate`
archive:516135 bytes, SHA256
`88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09`,
upstream Git `cfb5cae9561349eb4067015c60421977cfd066de`.
The two original licenses, original `Cargo.toml.orig`, notices, examples, tests
and testdata are preserved byte-for-byte. `Cargo.toml.upstream` also retains the
published Cargo-normalized manifest before the maintained changes.

This first controlled source slice is an application-adoption prerequisite,
not an application dependency selection or current HDFS capability. It makes no
new network, vault, Reader, source, Query or native acceptance claim. Upstream
ordinary interfaces retain their documented general trust assumptions; the
intended application entrance is the finite `prisena-checked` feature below.
No upstream test, fixture, crypto, credentials, authentication, service, Docker,
negative/fault or stopped SASL verification was executed for this slice.

## Finite checked interface

`checked::CheckedServiceCredential::import(parts, expected_client,
expected_service, now)` accepts borrowed authenticated-producer metadata and
secret spans. It validates all fields before making owned copies. The caller
supplies independent expected named identities and is still responsible for
Host/KDC authenticity, authorization, funding, binding, Generation, epoch,
readiness, endpoint confinement and issuer/local validity correlation.

The wrapper privately owns `Credentials`; it provides no raw credential,
mutable borrow, Deref, Clone, cache, profile, file or network operation. Its
actual end time is available as safe metadata. The client must use ordinary
name type1. Service name types1–3 are supported advisory hints; exact structured
realm/components determine the named identity. Reject TGS/WELLKNOWN services,
foreign realms, forwarding/proxy/postdating/renewable flags and a renewable
horizon. No unselected entry or ambient identity is imported.

| Surface | This constructor's bound |
| --- | --- |
| Complete Ticket DER |1..65536 bytes; exactly one canonical supported Ticket |
| Session and Ticket encryption |Actual type20; session key exactly32 bytes |
| Principal |1..8 components; realm/component1..255 UTF-8 bytes, no controls; ASCII realm; conservatively escaped canonical text at most1024 bytes |
| Time |Unix0..253402300799 (four-digit GeneralizedTime); microseconds0..999999; nonnegative coherent authtime/start/end and currently valid |
| DER |Known fixed-depth schema, exact complete TLVs, minimal definite lengths/positive integers, ascending unique supported context fields |

Ticket preflight independently checks its actual visible tkt-vno5, realm,
structured service name, encrypted-data type20 and bounded nonempty ciphertext.
Client, flags, session key and times are **inside server-encrypted Ticket data**;
this client cannot independently prove those from the opaque DER. Those supplied
values must come from the authenticated Host/KDC reply and remain bound to it.
Principal byte components are never split, normalized or case-folded here.
This module is not a canonical textual principal parser or a keytab importer.

`InitiatorContext::new_checked(&credential, CheckedTime)` rechecks validity and
uses that exact caller time to encode the Authenticator. It requests precisely
flags62 (mutual, replay, sequence, confidentiality, integrity), with no delegation,
user-to-user or channel-binding option. Session key20/32 is checked before
random-key creation, authentication encryption or any context key derivation.

Its AP-REP entry preflights the entire bounded GSS token before upstream decoding,
checks actual encrypted-data type20 before session-key decryption, then preflights
the complete decrypted EncAPRepPart. An acceptor subkey must be20/32 before its
owned Key/context commit and before message-key derivation. The selected actual
message base key is checked again before `ContextKey::new`. A receive sequence is
required. Strict reply errors become one fixed public error and a terminal
context; state inquiry and subsequent derivation agree that it is unusable.

This context is still a low-level GSS primitive. An owning RFC4752 mechanism must
retain original monotonic/issuer deadlines and check validity before **every**
subsequent operation, enforce both sequence directions and confidential records,
limit allocations and output copies, and own actual stop/drain. Returning a
context here does not qualify those caller responsibilities.

## KDC guard feature and remaining Host work

The separate `prisena-enctype20-kdc` feature adds actual AS/TGS reply-encryption,
Ticket-encryption and returned-session-key guards, with actual TGT input key
checks before TGS protection. AS/TGS requested enctypes must be exactly `[20]`.
These are opt-in production-source guards, not a qualified Host acquisition API.
The ordinary public client still has general canonicalization/referral/fallback,
profile/discovery, blocking transport, per-I/O timeout and generic DER behavior.
FAST/SPAKE/OTP/PKINIT/forwarding and other ordinary paths are not adopted by these
guards. A future explicit keytab-only Host path must prevent their selection,
check every actual key role and provide externally driven bounded numeric I/O,
absolute deadline, cancellation, payment, full-input preflight and actual join.
No `spawn_blocking`/future timeout is claimed to stop KDC work.

## Secret ownership and exact limit of this change

`Credentials` Debug redacts ticket and identities; `ServiceKey` Debug redacts
identity/key. `Key` already had a redacted Debug implementation. Checked owners
have no revealing Debug representation.

`Key` now immediately owns constructor input through `Zeroizing`, including
unsupported-type/length error returns; its successful stored bytes and private
per-operation derived buffers use that owner. `ServiceKey::Drop` invokes zeroize
on its initialized raw key bytes. Each `SpecificKeys` Kc/Ke/Ki derivation is
immediately wrapped independently before the next fallible derivation, so partial
construction does not leave a successful earlier bare Vec. For enctype20 the
base/session/subkeys and Ke are32 bytes; Ki/Kc are24 bytes. AES, HMAC and SHA2
zeroize features are selected, using exact `zeroize1.9.0`.

The checked credential wrapper wipes its retained Ticket on Drop. Initiator
Authenticator and decrypted AP-REP buffers use `Zeroizing`. These source owners
are **not complete erasure coverage**: generic Credentials/ccache copies, keytab
raw sources, KDF and DER builders, encoded key/authenticator intermediates,
AS/TGS plaintext, messages/Verified output, application and IPC aliases,
allocator/compiler/register/OS copies and every other crypto temporary have not
all been audited or converted. Public ordinary Clone/API paths are retained.
Dropping a secret owner proves neither issuer revocation nor whole-process
byte erasure. There is no whole-constructor allocation or funding proof.

## Source and compile-only verification

`source-inventory.json` records every original and maintained file mode/hash,
all added files and the exact `checked-client.patch`. `verify-source.py` reads
but never extracts or executes the supplied immutable archive. It validates
complete original/current path sets, original and maintained hashes/modes,
unchanged preserved source/licenses/manifests, and reconstructs the exact patch.
Metadata files cannot hash themselves; the caller binds their identities.
All source deltas are in production spans; preserved test-only source bytes and
all testdata remain unchanged and were not semantically reviewed or executed.

The independent `checks/` workspace compiles production libraries only. It is
not a unit test suite and supplies no real peer, credential, crypto or native
application evidence. Its exact lock adds only controlled krb5 and zeroize1.9.0
to the retained prototype graph. Use a selected Rust1.98.1 toolchain and explicit
private Cargo home/target paths:

```sh
python3 third_party/krb5/verify-source.py --archive /absolute/krb5-1.0.0.crate
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 check --manifest-path third_party/krb5/checks/Cargo.toml --lib --offline --locked
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 check --manifest-path third_party/krb5/checks/Cargo.toml --lib --features strict --offline --locked
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 clippy --manifest-path third_party/krb5/checks/Cargo.toml -p krb5 -p prisena-krb5-source-checks --lib --offline --locked -- -D warnings
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 clippy --manifest-path third_party/krb5/checks/Cargo.toml -p krb5 -p prisena-krb5-source-checks --lib --features strict --offline --locked -- -D warnings
```

Paths above show the intended inventoried location after adoption; this candidate
was authored in an isolated temporary directory. `VERIFICATION.prisena.json`
records actual commands/results and unfinished gates. Do not run inherited
upstream tests or examples as a substitute for a separately authorized, frozen
normal application integration cohort.
