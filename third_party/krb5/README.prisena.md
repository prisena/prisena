# Controlled pure Rust provider — bounded Host acquisition v6

This maintained source retains the complete published krb5 1.0.0 archive,
original manifests/licenses and opaque upstream tests/testdata. The prior v5
guide, verification, inventory and exact patch remain under `history/v5/`.
The root dependency version/features and existing checked cryptographic policy
are unchanged; this is a controlled implementation correction under ADR-0232.

## Correct the internal workspace quote without changing the total

The previous full 16 MiB Working payment left no room for independently paid
service output inside the selected 16 MiB Kerberos-owner total. v6 reserves
10 MiB Working, based on the complete frozen source/layout calculation in
`HOST_WORKING_BOUND.prisena.json`: 10,473,545 bytes, with 12,215 bytes rounding
headroom. The internal 4 MiB draft was never adopted and is superseded by this
complete calculation. The original total stays 16 MiB.

The refreshed actual numeric Host/KdcIo/v2 ledger source was compiled with the
ordinary Rust 1.98.1 production path. The complete returned run future is 3,584
bytes. Separate diagnostic LLVM emission disabled shared generics to expose
helper bodies; it is analysis, not a shipping compiler setting. The mechanical
fixed-value over-sum covers 11,413 actual production definitions, including
inline/shared helpers, the exact shipping core/alloc/std modules, bounded wire
recursion and selected formatting reentry. All retained heap/wrapper rows,
external crypto/chrono and the final callback/zeroize supplement remain added.
It deliberately overcounts unused functions/objects. It is not machine stack,
allocator usable-size, actual measured live heap or RSS evidence.

Compile-time gates reject incompatible 64-bit container, private owner, permit,
reply/member and complete future layouts. They do not qualify arbitrary custom
HostIo/HostFunding implementations. Actual caller/controller/IO buffers retain
their original payments. Service members and collection backing stay separately
paid through final release. Even permitted field maxima can be refused by the
original aggregate, total, deadline or remaining headroom. GSS context creation
needs its own original payment after genuine acquisition/IO retirement.

Two selected AS tracing calls are disabled only for the Host-acquisition feature,
preventing an arbitrary subscriber from allocating/retaining outside the quote.
Fixed diagnostics are retained. A nested INTEGER guard is equivalently collapsed
for actual strict Clippy. The full production-only provider lint additionally normalizes 20 existing
warnings: equivalent let chains, divisibility checks and fixed chunk iterators.
Two mutable iterators retain iter_mut; typed four-byte copies and the redundant
whole-block conversion preserve exactly the prior bytes and call order. This
changes no algorithm or selected authority, including unused legacy modules.
No protocol admission, identity, encryption/key role,
nonce, validity, source, cancel or fallback rule is loosened.

## Caller retirement and gates

The frozen concrete caller fixes Darwin lazy Mutex backing: it prepays and warms
the backend before alias publication. Its private AccountArc releases actual
Arc backing and Mutex backend before returning control credits; a persistent
global 71-byte baseline is explicitly distinct from operation zero. That caller
source and its actual producer/native acceptance must still be integrated and
qualified independently. This provider does not implement actual stop/join by
dropping a future or issuing a timer receipt.

`VERIFICATION.prisena.json` binds the source-study identities. The owning
application record `docs/research/hdfs-kerberos-owner-budget-verification-20261029.md`
records actual installed-source gates and any later normal runtime. A Cargo
dependency reporting Fresh is not provider lint proof: record an actual strict
Clippy-driver dispatch. Production checks never execute original upstream
tests/examples or the stopped authentication/fault workloads.

No application HDFS action, credential delivery, Reader confinement, negotiated
security/source matrix, native import/Parquet/SQL or release support is enabled
by this source correction. Linux/Docker results retain their own cohort and do
not inherit this macOS caller-layout proof.
