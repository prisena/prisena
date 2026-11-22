# Inventoried Kerberos provider

## Stock HDFS acquisition

The `prisena-stock-hdfs` feature extends the original checked KDC schemas to
AES enctypes 17–20 using the existing cryptographic profiles. It checks one
explicit client and one to eight distinct, same-realm NameNode services,
validates reply structures within 64 KiB before materialization and keeps the
exact service tickets and their shared TGT behind opaque Host owners. The
Host supplies the checked clock, TCP exchanges and the original
operation limits. The stock entry point uses no profile, cache, DNS or referral
lookup. The historical checked acquisition feature retains its enctype 20
policy. The two entry points share structural validation and have separate
credential ownership.

The stock AS request offers all four AES session types. Its preauthentication
and encrypted AS reply remain restricted to keys actually present in the
admitted new keytab version. A service ticket's expiry is bounded by the TGS
request and the TGT's expiry. [MIT enctype selection](https://web.mit.edu/kerberos/krb5-latest/doc/admin/enctypes.html#enctypes-in-requests) · [RFC 4120 §3.3.3](https://www.rfc-editor.org/rfc/rfc4120.html#section-3.3.3)

An opaque stock ticket owner can start GSSAPI for its exact, still-valid
client and NameNode service. The initial token's bound uses the service
session key's actual enctype. The AP-REP must use that key's type and echo
the authenticator's time. An acceptor subkey uses one of the four admitted
AES types and its exact width. The ticket owner allocates a distinct
authenticator time for each use. The pending exchange is consumed when a
reply is checked, and the original expiry is checked at reply admission and
before borrowing message protection.
[RFC 4120 authenticators](https://www.rfc-editor.org/rfc/rfc4120.html#section-3.2.3) · [RFC 4121 context establishment](https://www.rfc-editor.org/rfc/rfc4121.html#section-4.1)

The published version, archive, original manifests, licenses and cryptographic
implementations retain their identities. `source-inventory.json` and
`checked-client.patch` cover this maintained source. The restored v8 tree and
its exact inventory and patch are available at the
[restoration merge](https://github.com/prisena/prisena/tree/9538978a8b097db91ebe0cda03b9b2715a7b9435/third_party/krb5).

The approved group entry point uses one AS exchange sequence, then requests
each exact service through the same caller-owned KDC I/O. It checks every
ticket again before publishing the ordered group. The single-service entry
point uses that same path. [Owner approval](https://github.com/prisena/prisena/issues/1217#issuecomment-7080728754)

## Archived controlled provider v8

The complete published krb5 1.0.0 archive of 143 files, original manifests/licenses,
opaque tests/testdata and existing histories remain intact. The maintained
manifest still declares Rust 1.85/edition 2024; versions, dependencies, features,
members and security policy are unchanged. No recursive v6/v7 history patch copy
is added.

## Service-only surface and finite MSRV correction

The v7 service-only surface remains: checked preflight reuses the original whole
borrowed validation without allocation, and service_parts borrows only one
immutable checked service owner's fields. Import still copies only after full
validation. Neither method exposes raw Credentials, TGT, keytab, profile/cache,
KDC, resolver or an owning secret copy. Every delivery/import/context owner still
needs its original payment through actual retirement.

The actual v7 full-provider strict-driver replay preserved the true provider
package MSRV 1.85 and failed ten incompatible_msrv items: is_multiple_of required
1.87 and array as_chunks/as_chunks_mut required 1.88. Old strict zero results did
not establish qualification under this current MSRV-preserving environment;
they are not reinterpreted as passing it. v7 actual Core/Auth/provider production
check0 remains a separate fact.

v8 changes only those ten reported production items. Fixed positive divisor
predicates use equivalent remainder checks. Complete chunk iteration uses
chunks_exact/chunks_exact_mut, preserving width, order and discarded remainder;
SID decoding spells the same four indexed octets. Two actual active production
profile spans use an infallible conversion from each exact mutable chunk to the
original mutable fixed-array reference before existing crypto operations.
Conversion uses a fixed invariant message; exact chunk size makes failure
unreachable. Existing crypto call order, byte access, mutable array type and all
other profile bytes are unchanged. No algorithm, IO, fallback, accepted input,
allocation quote, lint suppression or manifest floor was changed.

The finite independent source review and full archive/inventory/exact-patch
refreeze are source evidence. A fresh actual provider strict-driver replay with
correct package metadata, current production checks and new complete
source/layout/features/artifact qualification remain required. Whole-file
formatting/tests were not used; production prefix and narrowly authorized active
production fragment projections avoid original test semantics. No source-level
equivalence or old field quote establishes unchanged codegen/layout.

## Historical evidence and unchanged ceilings

Immutable v6 is
[f9f2847197240327ef70702e81594b80adc68772](https://github.com/prisena/prisena/tree/f9f2847197240327ef70702e81594b80adc68772/third_party/krb5),
with its published
[Host Working proof](https://github.com/prisena/prisena/blob/f9f2847197240327ef70702e81594b80adc68772/spikes/hdfs-pure-rust-client/host-working-proof/README.md)
and
[owning verification record](https://github.com/prisena/prisena/blob/f9f2847197240327ef70702e81594b80adc68772/docs/research/hdfs-kerberos-owner-budget-verification-20261029.md).
Existing histories and HOST_WORKING_BOUND.prisena.json remain byte-for-byte
unchanged and historical. Neither v3/v6 Mac proof nor old Linux normal results
qualify the new service APIs, changed import/iterator/conversion codegen, current
caller/account or new export/import/error/drop/root-future cohort.

Working remains 10 MiB within the unchanged 16 MiB Kerberos-owner total;
Job/aggregate remain 128/256 MiB, and the complete maintained source ceiling stays
8 MiB. Retaining a quote does not prove v8 coverage. Original caller config,
keytab/reply/crypto IO/task/control/native owners and all simultaneous copies and
aliases remain in their original dimensions, paid before ownership and retained
through actual release. Requested layouts are not allocator usable size,
machine stack, kernel memory or RSS. Field maxima may refuse earlier.

VERIFICATION.prisena.json binds current source/refreeze/review facts and the
preserved failed v7 invocation. The unchanged verify-source.py checks the exact
archive, complete file/mode inventory and full patch; its pass is not adoption.
Actual Host-controlled cross-process Reader debit, current native authority,
private-FD/SCM_RIGHTS delivery, confinement, original witness/access-vector source
and final fences, IO stop/join/reap and last-alias/account retirement remain
separately unimplemented/unqualified. ReaderFunding has no implementation;
a Reader-local account or successful callback cannot replace the original
partition. No native browse/Parquet/Preview/SQL, auth/network/Docker, application
activation or distribution acceptance follows. Original tests/examples and
stopped fault/replay/tamper/stress/sanitizer workloads remain unrun.
