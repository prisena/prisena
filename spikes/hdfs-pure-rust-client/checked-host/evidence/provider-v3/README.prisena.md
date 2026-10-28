# Controlled pure Rust provider — owned RNG/source v3

This excluded candidate preserves all143 original files/licenses/manifests of
krb5 1.0.0 (archive516135B, SHA256
`88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09`).
The [frozen v2 guide](history/v2/README.prisena.md) describes the unchanged public
Host/checked interfaces. Exact earlier inventory/patch/results/guides remain in
`history/v1/` and `history/v2/`; those earlier runtime/compile claims are not
silently relabelled as v3 evidence. Root/application dependencies remain unchanged.

## Owned entropy delta

Four selected production entropy points now use explicit, fallible
`rand::rngs::OsRng.try_fill_bytes`: AS/TGS nonce, initial GSS sequence number,
`Key::random` initiator subkey, and profile encryption confounder. All entropy
failures map to fixed error literals/variants; no selected `fill_bytes`,
`next_u32`, `thread_rng` or `rand::random` fallback is used. Key and confounder
buffers obtain wiping ownership before filling, including partial failure.

The private realm map becomes `BTreeMap`: the selected empty KdcClient no longer
initializes default HashMap/RandomState TLS seeds. Its private insertion/lookup
semantics and the public Host interfaces are preserved. No fixed-seed hasher or
weaker Kerberos RNG is substituted.

`RNG_SOURCE.prisena.json` binds the four inspected definitions and exact source
chain. Static review follows rand_core0.6.4 OsRng to getrandom0.2.17 and macOS's
getentropy backend, which calls libc::getentropy in chunks<=256B. The successful
Rust path shows no own TLS/cache/heap RNG owner. This is **not** a claim about
OS/libc internal state, errno TLS, the entire binary, or ordinary unselected APIs.
With std enabled the error conversion may briefly Box a nonsecret getrandom
error; fixed map_err discards it. No entropy-failure or crypto workload was run.

## Pre-encoding combination dimensions

The allocation-free `checked::encoded_size` helpers compute checked DER lengths
from admitted actual principal/ticket/PA dimensions before large selected
encoders. They include TLV length-of-length, explicit fields, application+
SEQUENCE wrappers, type20 encryption's16B confounder+24B integrity overhead,
GSS's24B checksum, encoded subkey and fixed mechanism/token framing. Generated
nonces, sequences and microseconds use their maximum selected INTEGER widths.

`new_checked` checks its complete initial GSS-token upper bound **before**
random-key/sequence generation, Authenticator encryption or AP-REQ construction,
and still checks actual output1..65536B. Selected Host AS/TGS private Net hooks
check the complete request combination before nonce/body/Auth/AP-REQ encoding;
final complete request wire/schema checks remain. AS accounts the actual current
preauthentication values and optional informational PA149; TGS accounts one
exact TGT AP-REQ and selected body. Ordinary Net implementations retain their
compatibility default; the selected private HostNet always performs these checks.

The service Ticket field limit stays65536B. A valid individual Ticket need not
fit with the other fields inside a65536B control frame; refusal is an explicit
combination limit, not a smaller fixture-derived Ticket allowance. These helpers
admit only the existing no-delegation/no-channel-binding, plain same-realm,
20-only recipe. Host checkpoint already refuses `now+lifetime` beyond
9999-12-31, and CheckedTime bounds the initial context time, supporting fixed15B
KerberosTime contents. The helpers do not introduce a generic ASN.1 encoder.

## Payments and limits retained

The Host API remains `HostAcquisition::new(...); owner.run().await`, with external
HostIo/clock/deadline/cancel and retained service payments. Incoming reply/inner
DER checks, exact AS/TGS identities, issuer validity and no-referral behavior
remain as documented in v2. The prior source-only16MiB quotation requires delta
review on this exact source; compiler success supplies no allocator/account proof.

The new checked context, first token, per-message derivation and any returned
token/plaintext have **independent caller payments** through their actual last
owners. No Funding argument was silently added to these APIs, and acquisition's
16MiB payment does not fund escaped contexts/tokens. Actual wrapper leases,
HostIo shutdown/join, generic Permit internals, logging infrastructure,
allocator-capacity semantics, every secret temporary, Reader/private supply,
vault/native application and distribution remain separate gates.

## Actual verification

`VERIFICATION.prisena.json` binds v3 production-only compile/Clippy/format/source
checks with explicit Rust1.98.1, target aarch64-apple-darwin. Source review found
no omitted selected size term; its15B time assumption is supported by the above
existing guards. No crypto, entropy, authentication, services, Docker, upstream
tests/examples, oversized/negative/fault/stress/sanitizer or stopped SASL work was
executed. All original test source/testdata bytes remain preserved.

```sh
python3 third_party/krb5/verify-source.py --archive /absolute/krb5-1.0.0.crate
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 check --manifest-path third_party/krb5/checks/Cargo.toml --lib --features host --offline --locked
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 clippy --manifest-path third_party/krb5/checks/Cargo.toml -p krb5 -p prisena-krb5-source-checks --lib --features host --offline --locked -- -D warnings
```

A future normal owned cohort must bind this exact provider and real caller
context/token leases. Passing earlier v1/v2 or finite Linux integration does not
qualify these v3 artifacts or enable app HDFS by itself.
