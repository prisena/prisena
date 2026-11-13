# Native HDFS authentication adapter

This engine-free workspace leaf implements ADR-0232's pure Rust configuration
and strict-keytab adapter over the exact controlled krb5 1.0.0 provider. The root
manifest disables defaults and patches that release to `third_party/krb5`; its
original archive and manifests/licenses remain preserved. The controlled source
inventory and exact patch are refrozen as described below. In this dependent
NativeInput source stack, Core invokes `confirm_keytab` for native keytab import
and its distinct vault envelope, while the service-only export remains internal.
Application acquisition/Worker callers remain unconnected; no HDFS network
action is enabled by that input path. Native input/vault acceptance remains
pending and is not inherited from historical component checks.

The leaf has no filesystem, socket, DNS, profile/cache, JVM, MIT/Heimdal or system
Kerberos entry point. `confirm_keytab(client, raw)` borrows native-owned bytes
and returns only safe selected-key facts. `prepare(config, raw, subset, funding)`
validates the exact authorized service subset and reserves preparation ownership.
`begin` creates one acquisition owner; its async `run` returns checked service
credentials, retaining the immutable nonsecret configuration binding.

The caller wraps its original IO in `AcquisitionIo::new(io)` and passes that
owner to `begin`. This allocation-free, transparent wrapper first matches the
error's realm/service and any supplied client identity against the provider's
preflighted AS request. Only a matching bounded DER `PREAUTH_FAILED` is refused
as the existing fixed `Protocol` failure before the informational-PA
compatibility retry. Foreign identities continue to provider preflight and
retain `OuterReplyPreflight` / `Identity`. TGS replies remain entirely with the
provider, which has no corresponding retry. Normal `PREAUTH_REQUIRED`
negotiation continues unchanged. A wrapper-refused reply is dropped
at the IO boundary (`ExternalIo` diagnostic checkpoint) and is absent from
provider reply-byte progress; the Host's original actual IO accounting still
includes it. Authentication, policy and environment errors remain **not further
classified** here. The original IO/owner/payment retirement obligations survive.
`Protocol` / `ExternalIo` remains a local refusal marker, not an AuthPaused
classification; HD-1 must not infer a bound authentication failure from an
unadmitted peer error.

The earlier 10,473,545-byte requested-layout record and normal Linux auth/read
cohorts predate `AcquisitionIo` and do **not** cover this wrapper, its changed
exchange future or current source/caller cohort. Independent review forced
native `HdfsCheckOperation::run` codegen at `761a4149` and observed the selected
provider's 8 KiB run-layout gate pass. The dedicated Core codegen unit test now
forces that native instantiation without polling it. Ordinary auth/NN tests and
`cargo check` alone do not instantiate `AcquisitionIo<KdcIo>`; prior ordinary
Core tests did not force it either. This one compile-time gate is not a complete
Working/caller allocation proof or a normal/native runtime qualification. Those
source-bound qualifications still require fresh evidence for this wrapper.

## Identity, current key and output

The complete keytab is validated before selection: at most 45 KiB, 64 live entries
and 256 records, including entries unused by this client. Matching means exact
structured realm/components and the ordinary client name type. Find the highest
nonzero KVNO across all matching entries, then require exactly one enctype20 key
of 32 bytes at that version. An older usable key never substitutes for the current
version. Principal components construct provider identities directly; no joined
text reparsing or implicit canonicalization occurs. Current provider/keytab
components and realm are each limited to 255 decoded bytes.

The private parser is the unchanged production prefix of the previously reviewed
repository keytab leaf, with crate-only attributes and compile-fail documentation
fences removed; no test tail is copied. `keytab-source.json` retains the exact
origin, hashes and derivation. Its unused accessors stay private; this crate
exports no long-term-key getter.

A native caller must already authorize the original Connection Revision, Binding,
Generation and selected services. Configuration membership grants no authority.
At most 65 selected NN/DN bindings retain their original ordinals. Explicitly
shared named service principals acquire one service credential, with a fixed
ordinal map. There is no all-DN acquisition, endpoint discovery or implicit SPN.

Preparation borrows raw keytab bytes rather than copying the selected key. The
issued `AuthServiceSet` borrows only immutable configuration bindings; it does
not borrow preparation or raw keytab storage. It exposes checked immutable
service handles and safe actual dimensions, never raw Credentials, session keys
or TGT. Creating a GSS context/token requires a separate caller payment through
its actual final owner.

## Ownership and caller obligations

Validation precedes owned identity/list allocation. Preparation retains a separate
256 KiB Working payment; provider acquisition separately reserves 10 MiB. These
quotes do not replace original operation/application aggregate accounting,
caller object/IO/reply ownership, allocator bounds or actual socket counters.
Issued credentials retain their provider payments. Safe acquisition progress is
logical provider progress, not socket bytes or process RSS.

HD-13's `AuthServiceSet::into_owned` moves that same provider collection,
ordinal map and payments into `OwnedAuthServices`, without copying any ticket
or key or acquiring again. This lets the Host keep the actual service outputs
beside its separately paid encoded capsule until private delivery ends. Native
configuration/source correlation remains independently owned by the caller;
the owned set grants no source access, refresh, or weaker validity check.
Its separate [HD-13 adaptation record](HD13.source.json) and
[patch](hd13-owned-service-output.patch) preserve the earlier inventories and
patches. New caller checks and evidence are recorded separately in the
[handoff record](../../docs/research/hdfs-host-service-delivery-ownership-20261103.md).

`begin(&mut self, ...)` is single-use, even if it fails. Its supplied monotonic
deadline, remaining exchanges/logical bytes and finite nonrenewable lifetime come
from the original authorized operation. The caller keeps the acquisition owner
outside its cancellable future and performs real IO stop/join before releasing
acquisition, preparation or the native raw-keytab owner. Dropping a future is
not evidence that its external IO has retired. Fixed error variants do not expose
raw principal, keytab, peer text or provider error chains.

Native import/vault staging and compensation, exact principal checks and OCC
are implemented by core/Tauri, with native interaction acceptance recorded
separately. Runtime lock/revocation, numeric endpoint authorization, Host aggregate
funding, actual KDC transport and Reader private delivery remain caller work.
The module does not grant a no-KDC sandbox, full secret erasure or account-zero
claim. [HDFS Connections](../../docs/HDFS_CONNECTIONS.md) and
[HDFS Reader](../../docs/HDFS_READER.md) own those application boundaries.

The provider now uses a source-bound 10 MiB Working payment inside the unchanged
**16 MiB total Kerberos-owner sublimit**. The frozen macOS Rust 1.98.1 numeric
Host/KdcIo/v2-ledger source has a complete requested-layout upper of 10,473,545
bytes. Service outputs and collection backing remain separate original payments;
actual caller IO/reply/config/controller owners compete for the remaining
headroom and can cause earlier refusal. Compile-time type gates alone do not
qualify arbitrary callers or another source/target cohort. Concrete native
acquisition/Reader remains unconnected; the [budget verification record](../../docs/research/hdfs-kerberos-owner-budget-verification-20261029.md)
separates this correction, installed-source gates and any later normal runtime.
The original source/security/native activation requirements are unchanged.

The later caller-domain correction adds explicit original-account reservation
methods for caller Rust crypto owners. A normal caller must include raw keytab
and KDC reply backing/owners, configuration, crypto-specific control/IO/socket
owners, the dedicated KdcAllowance plus its selected mutex-backing quote, and
conservatively its mixed authentication root-future quote in the same 16 MiB
dimension. Its generic executor and selected socket/platform backing
remain Job/platform payments; neither is a physical/kernel/RSS bound. The frozen
v3 macOS proof above used the old Host/KdcIo/v2-ledger caller. New helper/caller
source needs new source-bound and cohort qualification; a corrected selected
counter does not by itself establish complete native 16 MiB memory acceptance.
That historical caller-domain correction left the provider inventory and
10 MiB numeric selection unchanged. The later source refreeze is described below.

## Internal service-only Reader capsule

The staged `reader_supply` module implements a bounded receive owner and checked
service import for the private `hdfs_reader_supply` binary contract. The Host's
`prisena_core::hdfs_reader_export` encodes only borrowed, checked service material
under the same original `OperationAccount::reserve_kerberos_owned` payment.
Complete frame/member/independent identity/DER preflight precedes the first
imported credential. The receive owner and one-use slot retain exact original
Correlation, supply nonce and local deadline. Wipe/free precede payment release. Payment types are independently owning,
`Send + 'static` holds; that type bound alone does not prove a native payer.

ReaderFunding deliberately has no implementation: a new per-Reader Core/global
account would multiply the Host aggregate and is forbidden. The native
Host-controlled partition, post-confinement private FD, live source/Job/readiness/
Binding/Generation checks, full file witness/access supply and final process/
source receipts remain unfinished. This capsule is not a complete source grant.
Neither keytab nor TGT is exported. No app action invokes these entry points.

Controlled provider v8 retains the allocation-free checked preflight and borrowed
service-parts view, with ten equivalent production style/API corrections preserving
its declared Rust 1.85 floor. The exact full-source verifier, production check and
full-provider strict driver pass; the old v7 failed gate remains recorded. Its
full source inventory/patch is separately refrozen. The old v3/v6 complete Working/caller proof
does not qualify these changed paths or this new caller/cohort. Working stays
10 MiB and the total stays 16 MiB; new requested-layout/native qualification
remains required. See [the staged verification](../../docs/research/hdfs-service-capsule-verification-20261029.md).

## Source and compile gates

The independent `checks/` workspace has its own locked graph and controlled
provider patch. Its functions compile public preparation, acquisition, output
lifetimes, keytab confirmation and checked GSS interfaces; they are not executed.
The selected auth/provider package-feature tree must be checked against the
application's actual selection, separately from all-platform lock entries and
later combined Host or Docker features.

```sh
cargo +1.98.1 check -p krb5 -p prisena-hdfs-auth --lib --locked
cargo +1.98.1 clippy -p krb5 -p prisena-hdfs-auth --lib --locked -- -D warnings
cargo +1.98.1 check --manifest-path crates/prisena-hdfs-auth/checks/Cargo.toml --lib --locked
cargo +1.98.1 clippy --manifest-path crates/prisena-hdfs-auth/checks/Cargo.toml -p krb5 -p prisena-hdfs-auth -p prisena-hdfs-auth-interface-checks --lib --locked -- -D warnings
python3 third_party/krb5/verify-source.py --archive /absolute/krb5-1.0.0.crate
```

Keep provider checks production-library-only. Original upstream tests/testdata
remain opaque inventory bytes; stopped authentication validation is not resumed.
The independently recorded normal runtime cohort must bind this actual wrapper
and dependency selection; earlier excluded-client success is not inherited.

The [source-bound verification record](../../docs/research/hdfs-auth-adapter-verification-20261028.md)
records the actual installed production checks and new normal Linux auth/read
cohort, separately from unimplemented native callers.
