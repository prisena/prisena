# Controlled pure Rust provider — KDC inner-tag compatibility v5

This excluded derivative starts from immutable v4, handoff SHA256
`289768f78a6541a9f4a2d8b0c2b4161693510c6eb95fc89bc8fd1a84d861ab7e`.
The original v4 directory and normal case-b public receipts remain distinct.
Complete original krb5 1.0.0 archive143 files, manifests, licenses and opaque
upstream testdata remain preserved; archive516135B SHA256
`88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09`.

## One source-supported interoperability correction

[RFC4120 section5.4.2](https://www.rfc-editor.org/rfc/rfc4120.html#section-5.4.2)
defines application25 EncASRepPart and26 EncTGSRepPart with the same
EncKDCRepPart fields. Its compatibility note permits accepting26 inside an
AS-REP. The existing upstream `KdcRep::into_credentials` also accepts either
literal25 or26 before checking the request nonce.

The selected borrowed inner preflight previously accepted26 only for TGS.
v5 removes that one AS-only tag restriction and accepts only literal DER
application tags0x79 and0x7a. The now-unused private phase argument is named
`_as_reply`; no caller, phase selector or key usage changes. Complete DER byte,
node/depth/field bounds, actual session20/32B, ticket flags, service identity,
times, optional-field and PA checks remain. The outer AS-REP/TGS-REP phase,
actual encryption20, authenticated decrypt and subsequent nonce/issuer checks
remain independent and unchanged.

This is a **source-supported hypothesis before runtime verification** for the
case-b fixed `auth-host-inner-encoding` failure. That diagnostic does not expose
the actual inner tag, so no claim is made that a particular tag was observed or
that this change resolves the fixture. No raw KDC/authentication log was read.
No other admission rule was changed to make the normal fixture pass.

## Retained contract and limits

v4's fixed first-failure checkpoint/category/AS-TGS diagnostics are unchanged.
HostAcquisition still uses externally owned IO/clock/deadline/cancellation,
plain same-realm exact services and independently paid service-only outputs;
no profile/cache/DNS/referral/network fallback enters that path. Checked GSS,
actual20-only roles, fallible OsRng, pre-encoding combination bounds and all
original payment/stop/join requirements remain. Context/token aliases still
need independent caller payments through their last owners. These mechanisms
do not qualify whole allocators/RSS, complete secret-copy erasure, actual Reader
handoff, vault/native application, macOS or distribution acceptance.

## Actual verification

`VERIFICATION.prisena.json` binds explicit1.98.1 aarch64-apple-darwin host-feature
production-library check/Clippy with warnings denied, changed-file format, and
complete archive/source inventory verification. Other production source is
byte-identical to v4; earlier feature/runtime evidence is not relabelled as v5.
No entropy, crypto, authentication, Docker, upstream test/example, fault/replay/
tamper/stress/sanitizer or stopped SASL workload was run on this derivative.

```sh
python3 third_party/krb5/verify-source.py --archive /absolute/krb5-1.0.0.crate
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 check --manifest-path third_party/krb5/checks/Cargo.toml --lib --features host --offline --locked
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 clippy --manifest-path third_party/krb5/checks/Cargo.toml -p krb5 -p prisena-krb5-source-checks --lib --features host --offline --locked -- -D warnings
```
