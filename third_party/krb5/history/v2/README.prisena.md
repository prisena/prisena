# Controlled pure Rust Host acquisition candidate — source v2

This excluded source candidate adds actual compile-checked Host API code to the
[frozen v1 source slice](history/v1/README.prisena.md). All143 published files,
licenses, notices, original manifests and testdata of krb5 1.0.0 remain retained.
The immutable archive is516135 bytes, SHA256
`88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09`,
Git `cfb5cae9561349eb4067015c60421977cfd066de`.
`history/v1/` preserves the exact earlier inventory, patch, README and results;
its earlier claims/results are historical, not automatically v2 runtime evidence.

No application/root dependency is selected. This slice ran **compile/source
checks only**, no crypto, credentials, authentication, KDC, Docker, fixtures,
upstream tests, negative/fault or stopped SASL work. It prepares a new valid,
owned, normal KDC cohort. It does not qualify Host funding, all copies/zeroization,
actual IO cancellation/join, Reader, vault or native application behavior.

## Actual new API

Feature `prisena-host-acquisition` enables `krb5::host` and depends on both v1
checked/enctype20 features. `HostAcquisition::new(request, &io, &funding)` validates
borrowed identities/key dimensions and reserves its work payment before owned
principal/key/request copies. The request contains exactly one already admitted
native client key and1..65 exact unique services in that same realm. Client is
ordinary type1, key20/32 bytes and actual nonzero kvno; no fixture kvno/entry-count
constant is imposed. The caller owns complete strict keytab import and original
Binding/Revision/Generation/source authority. This module never opens a keytab.

`owner.run().await` is a **single-use async entry**. It never calls the old
single-poll `block_on`. HostIo may yield Pending, and the caller must await it.
Failure or dropping the run future does not permit another run on that owner.
The owner retains the work payment independently of that borrowed run future.
Host must hold owner outside the cancellable future, perform actual IO
shutdown/stop/join on abandonment, and only then drop the owner/payment.

The selected route constructs only `KdcClient::new` with an empty endpoint list,
exact20 lists, empty SPAKE, no forwarding/proxy/renewal/postdate, no FAST armor,
and a finite requested lifetime. It calls private async keytab AS, verifies exact
client and both visible/encrypted TGT service identities plus flags/key/time,
then directly calls same-realm `tgs(..., options0)`. The normal canonicalization,
referral/cache/default-profile helpers are not called. TGT validity is checked
again before each service. No TGT credential escapes; only safe actual TGT facts
are returned. Successful results contain every requested service in original
order; partial sets are not returned, renewed or silently replaced.

## External IO, clock, deadlines and budgets

`HostIo` owns actual transport. The private HostNet overrides `checked_direct`;
its TCP/UDP/resolver methods have unit resource types and always refuse. The
selected `exchange` intercept returns its checked result before the old socket,
DNS and transport fallback paths. Numeric endpoint allowlist binding is an
independent caller responsibility, not a free endpoint string supplied here.

`HostIo::exchange(&request, allowance)` receives one logical request and the
original absolute Instant deadline. It must bound numeric connect and every
length/body write/read by that deadline and cancellation, reject zero/high-bit/
oversized four-byte framing before its own body allocation, own all actual work,
and return **any outcome** only after that exchange's IO quiesces. The reply is a
funded caller-owned object exposing exactly one logical body, no prefix/trailer.
No hidden detached/blocking task, ambient resolver/default fallback, internal
retry, refreshed deadline or speculative access is allowed. If its future is
dropped, the Host retains owner/payment and must still actually close/shutdown
and join; dropping a future is never reported as that proof.

HostIo checkpoint supplies the trusted wall clock and checks cancellation and
revocation. Selected AS/TGS time generation uses that clock, not the ordinary
internal SystemTime fallback. The library compares the original Instant deadline,
rejects a backward microsecond clock and a requested lifetime beyond supported
four-digit GeneralizedTime, checks before/after each IO and plaintext preflight,
and checks every returned service again before final publication. CPU/crypto
steps are bounded-input synchronous work, not preempted by a dropped timeout.

The caller freezes exchange/logical-byte allowances; hard component ceilings are
73 HostIo dispatches and16MiB complete logical request+reply bytes. Dispatch counts
include transport/cancel calls with no socket bytes and do not mean KDC packets.
All AS rounds and the existing bounded information-PA compatibility round consume
the same original counters. Reply allowance is min(64KiB, remaining original
logical allowance), with zero refused before IO. Counts never reset/refund.
Four-byte framing/socket bytes, Host IO buffers and producer work are paid and
measured by the caller separately.

HostFunding supplies real owning permits. The owner holds one16MiB Working
payment from before its first owned copy until actual retirement. A returned
collection has its own retained payment; each returned checked service holds a
separate payment through credential Drop. The16KiB per-service overhead quote is
a conservative component payment recipe, **not a proven whole-constructor or
allocator bound**. Callback success is not evidence of real accounts, and this
library cannot attest external IO or caller payment implementation.

## Preflight location and limits

New request/reply wire code uses borrowed, allocation-free complete DER checks:
64KiB logical body,4096 TLVs, depth16, unique ascending schema context fields,
canonical definite lengths/integers, exact client/service/realm and actual20
algorithm fields. It bounds32 PA elements/16KiB values,16 enctype-info entries,
16 LastReq entries, salts1024 bytes and cookies4096 bytes. Unknown PA mechanisms
are refused; empty timestamp/FAST advertisements grant no FAST/SPAKE selection.
METHOD-DATA and ETYPE-INFO(2) inner DER are checked inside their OCTET STRINGs.
The complete decrypted EncKDCRepPart is checked before credential materialization;
actual session key must be20/32, flags/validity and exact service remain required.
TGS accepts the two RFC-compatible25/26 enc-part tags; AS accepts25.

The caller-owned reply passes complete/identity/algorithm preflight **before**
the first library-owned reply copy. Decrypted buffers are immediately wiping-owned
and preflight before the library creates their credential objects. The outbound
encoder still uses upstream Vec/DER/crypto builders over already admitted finite
identities/tickets under the owner work payment; complete request preflight is
**after encoding and before IO**. This does not complete pre-allocation proof for
every encoder/crypto/KDF temporary or all upstream allocation/error paths.
Those source/funding and complete-copy erasure gates remain open.

Fixed HostFailure values expose no upstream error/peer strings or raw principal,
ticket, key or token. The v1 checked entry and secret-owner limitations survive.
Optional PKINIT/tokio/SPAKE-NIST and ordinary general APIs are outside this exact
selected Host cohort. The final source/feature graph must prevent widening it.

## Minimal integration calls

The compile-only, nonexecuted `checks/lib.rs` demonstrates the exact signatures.
The real Host owns acquisition outside its cancellable run future:

```rust,ignore
let mut owner = HostAcquisition::new(
    AcquisitionRequest {
        client_key: ClientKey { principal: &client, enctype: 20,
                               bytes: selected_key, kvno: actual_kvno },
        services: &services, deadline: original_deadline,
        max_exchanges: 73, max_logical_bytes: original_remaining_bytes,
        lifetime: Duration::from_secs(300),
    }, &io, &funding,
)?;
let set = owner.run().await?;
let nn = set.get(0).ok_or(HostFailure::Policy)?;
let (context, initial_token) = InitiatorContext::new_checked(nn, checked_now)?;
```

Use `CheckedServiceCredential::client()/service()/endtime()` for immutable safe
identity/time metadata. `set.tgt_facts()` and `set.service_facts(ordinal)` expose
actual ticket/session type/length/end time, without a Credentials/key getter.
Update the existing RFC4752 mechanism's checked start to call `new_checked`, use
`endtime` for its original expiry and retain its state/layer/sequence/time guards.
NN/DN should accept checked credentials, not unpack/rebuild via generic ccache.
There is deliberately no TGT, raw Credentials or secret session-key getter.
Private IPC export/import/funding remains a separate next implementation seam.

## Verification and remaining work

`source-inventory.json`, `checked-client.patch` and `verify-source.py` bind the
complete original archive/current tree and exact patch, including v1 history.
`VERIFICATION.prisena.json` records actual v2 Rust1.98.1 production-lib commands,
source-only review corrections, first compile failure and unfinished gates.
Neither this target nor the declared upstream MSRV is a native app qualification.

```sh
python3 third_party/krb5/verify-source.py --archive /absolute/krb5-1.0.0.crate
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 check --manifest-path third_party/krb5/checks/Cargo.toml --lib --features host --offline --locked
CARGO_HOME=/absolute/private-cargo-home CARGO_TARGET_DIR=/absolute/private-target cargo +1.98.1 clippy --manifest-path third_party/krb5/checks/Cargo.toml -p krb5 -p prisena-krb5-source-checks --lib --features host --offline --locked -- -D warnings
```

Next run only a separately frozen, valid owned normal pure Rust KDC/HDFS cohort
on these exact sources and real numeric HostIo. It must verify authentic actual
keys/identities, true IO ownership/normal cleanup and file/range oracles. Full
actual cancellation/drain/allocator/secret-copy/Reader/native gates remain open;
no stopped, malformed, fault or negative work is implicitly restarted here.
