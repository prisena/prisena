# Atomic empty MEMORY-keytab factory

**Excluded native factory experiment; no Host credential owner or acquisition.**
This finite prerequisite for [Host acquisition](https://github.com/prisena/prisena/issues/814)
adds a controlled MIT-native factory. Root selected this smaller public seam under
the owner's standing recommended-configuration/implementation delegation; no
literal human answer specifying the symbol, limits or internal name is claimed.
The Rust keytab parser, vault, application dependencies and all existing tracked
sources remain unchanged.

## Interface and bounds

[native_factory.h](native_factory.h) is copied byte-for-byte to one new controlled
MIT source header. The factory takes a valid initialized explicit MIT context,
a readable fixed32-byte opaque identifier and writable output. Caller storage is
stable and nonoverlapping during the synchronous call. A trusted future owner
would generate the ID; this slice accepts public fixed fixture IDs and performs
no randomness or credential acquisition. No caller name, URI, path, profile
callback, file or environment selector enters this interface.

All32 bytes become lowercase hex after a fixed internal prefix. A compile-time
assert includes `MEMORY:` and NUL in the128-byte name ceiling. Under MIT's existing
global MEMORY registry lock, the factory inspects at most64 nodes. Existing names
are scanned only to the fixed candidate-name bound; byte comparison follows an
exact bounded-length match. An observed collision returns `EEXIST` with null
output and no extra reference. If64 nodes were inspected without that collision,
return `E2BIG` before allocating or publishing. A deeper collision under foreign
registry pressure may therefore produce `E2BIG`. With63 nodes a new table can
become the64th; with64 nodes a fresh ID cannot be admitted.

Fresh success uses the existing fully unwound empty-node allocator, sets native
refcount1 and links/publishes it under that same lock. It gives the caller one
actual close obligation. The factory does not select/import any principal/key,
create a credential cache, or call authentication, AS/TGS or GSS/SASL. Generic MIT
named resolve/dup/close remain unchanged: their callers can grow the registry
beyond64. This factory's bounded inspection/admission does **not** globally bound
the backend, native aliases, generic operations or allocator state. It is neither
a mutex/allocator wall-time bound nor a cancellation/funding proof. The fixed
name is an opaque process-local locator, not an authorization/hostile-native-code
isolation mechanism.

MEMORY keytabs are process-global by name. Official dup obtains a second native
reference to the same object. In this exact `HEIMDAL_COMPATIBLE` source, true
last-reference close removes the table and frees stored entries. Do not assume
a new object has a different address. Cursors hold neither a reference nor a
snapshot: stop/end them before mutation or final close, and never overlap final
close with users. No raw application/renderer handle interface is adopted here.
See exact upstream [resolve/close/add/iteration](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/keytab/kt_memory.c),
[dup](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/keytab/ktbase.c#L212)
and [entry destruction](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/keytab/ktfr_entry.c#L31).

## Immutable source and reproduction

Official MIT1.22.2 revision
`8570e77819563e036027e1da789d08ec9333ed4d`, archive SHA-256
`3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13`.
The complete original [source/mode inventory](../scoped-gss/upstream-inventory.json),
original [NOTICE](../scoped-gss/upstream-NOTICE), original
[README](../scoped-gss/upstream-README), per-file notices, exact
[scoped patch](../scoped-gss/scoped-source.patch) and
[loading patch](../loading/loading-source.patch) are preserved.
[predecessor.json](predecessor.json) pins all loading inputs and its frozen
verification at commit19c5c9cc. Preparation verifies that complete predecessor
before applying the [exact incremental patch](memory-factory.patch): only
`kt_memory.c`, `libkrb5.exports` and the added `prisena_kt_memory.h`.
[source-changes.json](source-changes.json) binds their bytes and modes.
No upstream source/license file is deleted. The complete tree has4870 entries:
4865 original, four earlier scoped additions and this one header.

From the repository root, use the already obtained exact archive and fresh
private output paths:

```sh
python3 spikes/hdfs-credential-kernel/memory-factory/build_and_check.py \
  /private/tmp/krb5-1.22.2.tar.gz /private/tmp/prisena-memory-factory-normal
python3 spikes/hdfs-credential-kernel/memory-factory/build_and_check.py \
  /private/tmp/krb5-1.22.2.tar.gz /private/tmp/prisena-memory-factory-asan --sanitize
python3 spikes/hdfs-credential-kernel/memory-factory/verify_source.py \
  /private/tmp/krb5-1.22.2.tar.gz /private/tmp/prisena-memory-factory-normal/source
```

No tool downloads code or runs upstream `make check`, earlier GSS/SASL fixtures,
services or network. The native consumer uses only explicit immutable-profile/
context and public factory/keytab operations with public fictional keys. Build
commands/consumer receive a stripped explicit child environment; no global
loader/authentication/default user profile/cache configuration changes.
Normal and sanitizer cohorts use independent new source/build/install prefixes;
source, headers, tools, installed files/symlinks, actual library hashes and dyld/
symbol origins are recorded. The consumer has a30-second process timeout; no
exception/timeout cleanup or hard-death qualification is claimed.

[TESTING.md](TESTING.md) distinguishes actual reds, ordinary consumer results,
sanitizer scope and unrun gates. [verification.json](verification.json) binds the
recorded runs. The controlled header is used from the verified source tree and
is not installed or published as an application ABI.

## Remaining gates

The full opaque Host owner, explicit principal/enctype/key-version selection,
canonical confirmation/vault/native-sheet/OCC lifecycle, original Binding and
Generation, real AS/TGS consumer/lifetime/controller, budgets/allocation funding,
release-failure matrix, hard-death/secret erasure and actual Job account-zero
remain unimplemented/unqualified. Local public zero-key copying is not an
issuer-valid credential or cryptographic/authentication test. Generic backend
allocation/lookup/dup/close and same-process native code are not confined by the
factory's cap.

This cohort still has broad upstream tools/libraries/cache/plugin/locator/export
paths and private absolute install names/rpaths. No complete native closure,
relocatable signed bundle, Reader confinement/private delivery/final receipt,
source authority, HDFS read or application support is adopted. AS/TGS/GSS/SASL
functionality in the new artifact cohort remains unqualified; earlier results
are not transferred. The interrupted separate validation remains stopped.
