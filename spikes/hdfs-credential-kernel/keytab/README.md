# Borrowed strict keytab v2 kernel

**Implemented excluded format parser; no application credential import or acquisition.**
This dependency-free `no_std`, unsafe-forbidden Rust crate is a finite prerequisite
for [Host acquisition qualification](https://github.com/prisena/prisena/issues/814).
It stays outside the root Cargo workspace and changes no dependency, vault,
build selection or application behavior. The owner delegated recommended
configuration and staged implementation; the primary agent selected this
reversible public seam and limits under that standing authority. No literal
human answer specifying Rust method names is claimed.

## Public interface and secret ownership

`parse_keytab_v2(&[u8])` validates the entire immutable input before returning a
private borrowed `KeytabV2`. `record_count()` includes holes and the first zero
marker; `entry_count()` counts live records. `entry(ordinal)` exposes a private
borrowed entry with structured realm/components, raw name-type/timestamp bits,
kvno8, optional observed kvno32 word, effective kvno, wire/native enctype metadata,
key bytes and residual-padding count. An out-of-range ordinal returns None.
The indexed entry may be parsed again from its validated record; it cannot read
beyond that record or acquire credentials. No partial inventory escapes failure.

The original input remains caller-owned secret data. The table holds only a
small private64-span index (each span two u16 values under the raw-byte cap),
not owned principals or keys. Entry/principal views use at most eight borrowed
components. The compiled macOS arm64/Rust1.98.1 layouts are table288 bytes,
entry200 bytes, principal160 bytes, each alignment8. These are this compiled
layout, not a wire ABI, allocator charge, whole stack/heap measurement or account
owner. The caller must bound/pay its file read, raw buffer, retained aliases and
future native/encoded copies. Dropping a view proves neither erasure nor revocation.

Table, entry and principal views implement no Debug, Display, serialization or
logging. Errors expose only typed kind/field, input-relative byte offset and
zero-based physical record ordinal when known. Keys are explicitly borrowed for
a future native importer; callers already holding these bytes can copy/print
them, so this interface is not a secret-extraction prevention mechanism. No view
or imported source/path belongs in a WebView DTO, settings, export or diagnostics.

## Selected finite format contract

| Surface | Fixed ceiling or rule |
| --- | --- |
| Complete raw input |45KiB/46080 bytes, including version, headers, holes and all fill |
| Version |Exact05 02 only; all integers big-endian; no v1/native-endian fallback |
| Physical record headers |256, including holes and the first terminal marker |
| Live records |64; refuse overflow rather than returning the first64 |
| Principal components |1..8, excluding the separate realm |
| Realm and each component |1..255 UTF-8 bytes, no NUL or Unicode `char::is_control`; no normalization, case-folding, unescaping or splitting |
| Key bytes |1..1024, opaque and not algorithm-validated |

All maxima are independent and need not coexist under45KiB. A header-only file
or complete holes-only file may be an empty inventory. The format does not
select the first entry or invent missing fields.

A signed32 record length is positive for a live record, negative for a hole,
and zero for termination. Reject INT32_MIN before inversion, partial headers,
missing physical extents and fields crossing their declared positive record.
Holes must be zero-filled. Physical EOF exactly between records is allowed.
After the first zero marker only all-zero terminal fill is accepted; that fill
is not more records. No nonzero hidden suffix is ignored or reinterpreted.

A live record contains component count, counted realm/components, name type,
timestamp, kvno8, enctype, counted key, then optional kvno32 and slot padding.
If at least4 bytes remain after the key, the first4 are always decoded as a
kvno32 word: nonzero overrides kvno8; zero retains it. `Some(0)` means an
observed zero word, not an effective override. Fewer than4 remaining bytes means
no word. Do not require low8 agreement or discard an unexpected nonzero word
as padding. All residual padding after this decision must be zero;1..3 trailing
zero bytes and a larger reused zero-filled slot are supported.

Preserve name-type and timestamp u32 bits, including post2038 timestamp bits;
timestamp is keytab metadata, not ticket validity. Preserve enctype u16 wire bits;
`enctype_mit()` sign-extends the FILE reader's signed16 interpretation into i32.
No metadata value proves cryptographic validity. Counted component delimiters
`/`, `@` and backslash remain literal data. UTF-8/control/size restrictions are
this selected importer cohort, not the full Kerberos principal syntax.

The official MIT FILE reader accepts some partial reads as end, seeks across
holes without checking their physical extent/contents, skips residual padding
and stops at zero regardless of trailing bytes. This parser deliberately has
stricter complete-input admission; it does not claim malformed-input acceptance
or error parity. Its kvno/reused-slot meaning follows exact MIT1.22.2
[`kt_file.c`](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/keytab/kt_file.c#L916-L1106)
and [format documentation](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/doc/formats/keytab_file_format.rst#L6-L51).
The [source inventory](source-inventory.json) binds exact bytes and the frozen
[loading cohort](../loading/README.md).

The parser accepts unused other enctypes/principals/key versions and duplicates
in input order. [ADR-0225](../../../docs/decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md)
allows unused entries but grants acquisition only to the explicitly confirmed
principal and admitted key role. Only a later native owner may select and check
actual enctype20/32-byte keys for MEMORY; this parser never imports all entries
or makes that algorithm/principal choice.

## Bounds and reproduction

The library has no allocator, unsafe code, runtime dependency, I/O, credential
resolver or background work. Initial parsing scans at most46080 bytes and256
record headers, validates at most64 entries with8 components each, and keeps a
fixed256-byte span index. Padding/hole/UTF-8 inspection is bounded by the same
input. Indexed entry projection revisits one at-most46074-byte record; scalar
getters are constant-time and do not perform native work. Repeated caller
requests are not an operation-wide work quota. No CPU deadline, cancellation,
native allocation payment or last-alias budget owner is supplied here.

Run the Rust checks from the repository root with a disposable external target:

```sh
CARGO_TARGET_DIR=/private/tmp/prisena-keytab-kernel-target \
  spikes/hdfs-credential-kernel/keytab/check.sh
```

The independent [positive FILE oracle](file_oracle.c) reads only the ten
hash-pinned public fictional zero-key fixtures, each in a fresh task-private
0700 directory as a0600 file. It constructs an explicit immutable profile,
resolves exact FILE paths and compares public cursor results internally to
separately fixed structured literals. It outputs fixed pass names and image/
symbol metadata, never key/principal dumps. No malformed/rejection input is
passed to MIT, and no default keytab/cache, MEMORY import, kinit, acquisition,
authentication, GSS/SASL, KDC or service/network operation is requested.

```sh
python3 spikes/hdfs-credential-kernel/keytab/run_file_oracle.py \
  --prefix /private/tmp/prisena-hdfs-loading-normal-20261027-b/install \
  --original-source /private/tmp/prisena-mit1222-explicit-proof/original
```

The command intentionally binds the already recorded19c5c9cc loading artifact
paths/hashes, installed headers, unchanged immutable-profile builder and original/
built-cohort FILE source. It does not download or rebuild MIT. The small C oracle
links the same five-library loading cohort, including its GSS library, but calls
only public profile/context/FILE APIs. Actual dyld images and12 symbol origins
are checked; loading a library does not qualify its unused functional paths.
The runner strips inherited authentication/loader/proxy/default-config variables,
cleans only its exact owned public fixture copies after actual helper exit/reap,
and records cleanup/absence plus source/binary/library/fixture/log hashes in its
fresh output receipt. Checked-in public hex, binary and logs remain reviewable. This is a local frozen artifact
oracle, not relocatable application delivery or complete runtime closure.
If exact ownership or actual child reap is uncertain, cleanup preserves the
copies and records failure. Only the successful reap/cleanup path was executed;
exception/timeout retirement and hard parent death are not runtime-qualified.

[TESTING.md](TESTING.md) records actual red/green cycles,18 unit tests,
5 compile-fail contracts and10 positive FILE fixture groups plus2 setup/image
groups. [verification.json](verification.json) binds tested inputs and artifacts.

## Separate remaining gates

Raw45KiB gives headroom, not a vault-envelope proof: hypothetical base64 data is
61440 bytes, leaving4096 under65536; the complete versioned secret envelope must
still fit64KiB and metadata2KiB. Canonical principal<=1024 UTF-8 bytes, selected
ASCII realm/single-realm policy, explicit native principal/key-role confirmation,
no-follow regular-file acquisition/native sheet/OCC/cancellation and actual vault
AWS compatibility remain unimplemented. Do not infer them from this parser.

Native MEMORY/TGT construction, original Binding/Generation/issuer validity,
actual copies/allocation/failure unwind/final-alias cleanup, externally driven
AS/TGS budgets and transport/deadlines/drain, MIT runtime closure, Reader private
supply/confinement/funding/final receipt, source authority and native application
acceptance remain open. Positive FILE reads qualify neither a credential owner
nor authentication, complete native cleanup or the interrupted separate SASL
validation. [Host acquisition qualification](https://github.com/prisena/prisena/issues/814) remains open; this crate changes no application support.
