# Controlled pure Rust provider — fixed failure diagnostics v4

This excluded source candidate is derived from frozen v3 at
`/private/tmp/prisena-krb5-owned-rng-draft-20261028`, handoff SHA256
`7ef3acac4e041c5cbc0c95408141ed7ca439648b8b9245a6cdd77ccb7c77aa41`.
It preserves all143 original krb5 1.0.0 archive files and the complete original
manifests/licenses/opaque testdata; archive516135B, SHA256
`88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09`.
Earlier v1/v2 frozen history remains unchanged. v3 controls/guide/results are
preserved by their original immutable source directory and handoff rather than
recursively embedding another full patch in this derivative.

## Fixed diagnostic seam

`HostAcquisition::failure_diagnostic()` returns the first recorded run failure
as `FailureDiagnostic { failure, checkpoint, phase, checked }`. The existing
HostFailure classes and failure return behavior are unchanged. Checkpoint,
KdcPhase(As/Tgs), and optional CheckedError category are fixed enums; there are
no principal/key/token/error strings, peer values, source error chains or bytes.
Class/checkpoint/category/phase are published in one AtomicU64 to preserve the
coherence of the first recorded failure. Getter reads make no allocation.

Checkpoints distinguish original control; request encoded dimensions; complete
request schema; original exchange allowance; external IO; complete outer reply;
reply ownership; decrypted inner reply; AS/TGS library processing; private TGT /
exact service admission; collection/service funding; checked import; and final
set admission. These are source observations, not proof of a remote cause.
Constructor errors have no returned owner and therefore retain only their
existing HostFailure classification. Repeat run still returns AlreadyStarted;
it does not overwrite an earlier recorded failure.

A caller can read the diagnostic after `owner.run().await` and before dropping
that owner. It must map these enums into its own fixed public errors; no general
upstream Display/Debug chain is needed. Acquisition logical progress remains
independently readable. Do not infer a successful or available remote service
from a checkpoint.

## Unchanged selected security and ownership

All v3 checks remain: exact bounded plain same-realm AS/TGS; externally owned
HostIo/clock/deadline/cancellation; no profile/cache/socket/DNS/referral fallback;
type20-only actual roles; checked service-only import; pre-encoding combination
bounds; strict checked GSS; fallible OsRng and BTreeMap; complete borrowed
preflight; independent retained service payments. No admission/parser rule,
cryptographic recipe, request/reply byte or entropy site changes in v4.

The16MiB Working payment is still a source-quoted selected reservation, not
whole-allocator/RSS qualification. Contexts, tokens, replies and all returned
aliases need independent real caller payments through their last owners. Host
still owns actual stop/join. Secret temporary erasure, allocator capacities,
logging/runtime infrastructure, Reader/private supply, vault/native app,
macOS/distribution acceptance and stopped workloads remain separate gates.

## Actual evidence

`VERIFICATION.prisena.json` records explicit1.98.1 aarch64-apple-darwin,
production-library-only default/strict/host compilation and Clippy with warnings
denied, format and complete source/archive inventory verification. The harness
adds a compile-only diagnostic getter use. No entropy, crypto, authentication,
services, Docker, upstream tests/examples, oversized/fault/replay/tamper/stress/
sanitizer or stopped SASL work was run on v4. Earlier normal runtime results are
not relabelled as evidence for this new source artifact.

```sh
python3 third_party/krb5/verify-source.py --archive /absolute/krb5-1.0.0.crate
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 check --manifest-path third_party/krb5/checks/Cargo.toml --lib --features host --offline --locked
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 clippy --manifest-path third_party/krb5/checks/Cargo.toml -p krb5 -p prisena-krb5-source-checks --lib --features host --offline --locked -- -D warnings
```
