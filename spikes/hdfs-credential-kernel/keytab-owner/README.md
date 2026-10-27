# Finite non-acquiring keytab owner

**Excluded native constructor/confirmation/ordinary-retirement experiment.**
This slice advances [Host acquisition](https://github.com/prisena/prisena/issues/814)
without acquiring credentials or changing the application, vault, parser leaf,
root dependencies, server, Worker or Reader. Root selected this finite native
interface under the owner's standing recommended-configuration/implementation
delegation. Ordinary client type1 and exactly-one20/32/nonzero-kvno are delegated
constructor restrictions, not literal human enum answers or new application
adoption. AS/TGS/GSS/SASL, authentication, services/network, real user keytabs and
the interrupted separate validation are outside this harness.

## Native interface and identity selection

[owner.h](owner.h) exposes only `hko_owner_create` and `hko_owner_retire` over an
opaque owner. Inputs are bounded borrowed structured entries, explicit canonical
client and configured realm; no path, MEMORY locator, native handle, arbitrary
profile map, callback or fake funding interface is accepted. The trusted native
adapter must hold the [strict parser's](../keytab/README.md) complete-input proof
and readable stable spans for the synchronous call. This C interface does not
parse raw keytab bytes or retroactively bound a caller's file read. Its descriptor
layouts are not a WebView schema or an adopted application ABI.

All descriptor counts/lengths/nonnull spans and their aggregate are checked
before **any span contents**. The declared source is2..46080 bytes; at most64
entries have1..8 components,1..255-byte realm/components and1..1024-byte opaque
keys. Aggregate borrowed realm/component/key lengths must fit the declared source.
Maxima are independent. Only then validate UTF-8/no NUL/Unicode C0/C1 controls;
the configured realm is additionally ASCII. Canonical client is1..1024 UTF-8
bytes. A fixed-stack framing pass bounds decoded components/fields and rejects
decoded controls before native principal allocation; MIT ordinary parse/unparse
remains authoritative. Ordinary unparse must reproduce the exact canonical text.
Require an explicit realm and exact configured-realm match; never split a literal
counted slash/@/backslash, case-fold or normalize Unicode.

Accept only inferred `KRB5_NT_PRINCIPAL`(1), refusing special TGS/WELLKNOWN and
enterprise/host-derived behavior. Raw keytab name-type hints stay metadata and
do not change structured identity or grant canonicalization/DNS permission.
Among matching principals, require exactly one native enctype20 entry, exactly32
key bytes and nonzero effective u32 kvno. Refuse malformed used-role dimensions,
zero and eligible duplicates/versions even when identical. Preserve high-bit
kvnos/timestamp bits without using file time as ticket validity. Leave other
principals/enctypes unimported. Confirm actual public key dimensions for20.
These restrictions do not assert that MIT generally forbids rotation or kvno0.

## Actual owned native work

A fixed12-relation immutable recipe supplies explicit realm,20-only lists,
weak/legacy refusal and no DNS/canonicalization. It accepts no caller relation
names, module, file or environment path. The existing immutable-profile adapter
is unchanged and hash-pinned; its fixed snapshot overhead is not reduced merely
because this recipe uses12 relations. Release the temporary profile after the
secure native context copies it, and retain the resulting context/profile and
parsed client until retirement.

Generate a private32-byte ID through the exact MIT random-octet primitive and use
only the [atomic factory](../memory-factory/README.md), at most3 collision attempts.
Capacity/entropy/native failures do not fall back. Import one fully formed native
entry with official magic constants, owned parsed principal and the selected
borrowed key via official `krb5_kt_add_entry`; its input descriptor is not an owning
entry and is never passed to the entry destructor. Source is not retained after
create. No default cache/keytab or credential acquisition occurs.

Safe confirmation comes from the **actual** MEMORY type and official start/next/
end cursor: require exactly one copied entry with matching principal/type/magic,
kvno/timestamp bits and20/32 dimensions, then end. Unparse that actual imported
principal and compare it to the admitted canonical input. Return only a fixed
canonical string, zero-based selected live-entry array position, kvno, client
kind, enctype and key length. No key, locator, native handle or raw import source
escapes. This is native import eligibility, not an issuer-valid credential,
authenticated client, committed Binding or cryptographic key-usability proof.

## Partial copies and retirement

Get/next may allocate key contents and then fail copying principal. Every output
is zero-initialized and cleanup-owned **before** the native call, released on all
statuses and reset after one release. Cursors end before table close. The owner
holds partial outputs/cursor state so ordinary constructor failures unwind them
through the same retirement routine. The official entry destructor does not null
freed fields; the wrapper does. Source add/copy/get/next/free/close behavior is
bound by the exact factory cohort, not inferred from metadata counts.

READY returns one owner plus confirmation. REJECTED/NATIVE_ERROR returns null and
zero confirmation only after known resources released. An unexpected native
release failure returns CLEANUP_REQUIRED and a terminal, caller-owned local
obligation; retain its dependent context/principal/handle. Subsequent retire
reports the stored failure without another native release. There is no retry,
reacquisition or global/background quarantine. Successful retire nulls the owner;
retiring null is idempotent. The interface requires exclusive use/retire, stable
storage, no reentrancy and no stale/forged C pointer. No raw native aliases escape.
Only ordinary successful release paths are runtime-qualified here; indeterminate
release, fault injection, hard death, cancellation/supervision and actual native
funding remain open. No handle clearing or counter is treated as Job account-zero.

## Exact cohort and reproduction

Use the immutable MIT1.22.2 archive revision
`8570e77819563e036027e1da789d08ec9333ed4d`, SHA-256
`3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13`,
with the exact scoped/loading/factory source and normal/full-library sanitizer
artifacts frozen by factory commit152322bb. [predecessor.json](predecessor.json)
pins all current factory inputs/verification. The original source/mode inventory,
patches, manifests and licenses are preserved; this wrapper adds no MIT patch or
root selection. Its runner verifies the complete4870-entry used source/mode tree,
installed190-entry package and library/header identities without executing older
native fixtures. Broader installed tools/exports/cache/plugin/locator paths and
private absolute install names remain unqualified application delivery.

From the repository root, use new private output paths:

```sh
python3 spikes/hdfs-credential-kernel/keytab-owner/run_checks.py \
  --mode normal --output /private/tmp/prisena-keytab-owner-normal
python3 spikes/hdfs-credential-kernel/keytab-owner/run_checks.py \
  --mode sanitized --output /private/tmp/prisena-keytab-owner-sanitized
```

The default archive path is the retained exact private cache; use `--archive` to
supply the same immutable archive elsewhere. Existing artifact paths must match
the frozen factory record. No tool downloads or rebuilds MIT. Source/header/
consumer/profile inputs are privately snapshotted for compilation; timestamped
before/after input and installed-artifact inventories reject drift. New consumer
dyld images/symbol origins are observed directly; predecessor expected identities
are separately labeled. Children have a stripped explicit environment and a30s
consumer timeout; no global environment/default user profile/cache changes occur.

[TESTING.md](TESTING.md) records public cases and evidence limits;
[verification.json](verification.json) binds actual normal/sanitized results.
Root/native application integration, vault/native-sheet/OCC, original Binding/
Generation/issuer validity, complete envelope, externally driven AS/TGS/controller,
all cryptographic roles, release/allocator failures, real funding/erasure, Reader
private delivery/confinement/final receipt, full native closure/signing and actual
HDFS support remain separate. #814 stays open; earlier GSS results are not
transferred and its new functional cohort remains unqualified.
