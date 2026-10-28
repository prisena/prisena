# Pure Rust RFC 4752 mechanism source prototype

> Later evidence, 2026-10-28: the separate [normal Docker integration](../integration-client/VERIFICATION.md) passed pure Rust authentication and native reads. This page retains its original source/compile-only scope.

This standalone ordinary library implements the finite normal initiator path over
exact `krb5 =1.0.0` with default features disabled. It has no main, tests, examples,
build script, KDC/transport code, or application integration. This source has not
been formatted, compiled or run by its author. There is no runtime result claim.

## Input and authority boundary

`Mechanism::start_pre_authorized` borrows an existing `&Credentials`. The caller
must already admit its provenance, exact authorized client/service, actual DER
Ticket identity/enctype, service-only use, Job/source binding, expiry and budget.
This is not secure credential import or a constructor for production authority.
In particular, `ticket_enctype` and `server` are caller-provided fields; this
module does not invoke `ticket_server` or parse DER to establish their coherence.
No default cache, file, environment, DNS or KDC is consulted by this module.

Allocation-free local guards check a nonempty Ticket of at most 16 KiB, reported
ticket/session enctype 20, actual supplied session-key length 32, non-invalid
ticket, valid time interval, and bounded nonempty/control-free principal fields.
Client has one to eight components; the service has exactly two and cannot be
`krbtgt`. Each component/realm is at most 255 UTF-8 bytes, and the sum of field
bytes is at most 1024. These are finite prototype constraints, not a general
Kerberos compatibility claim or exact expected-peer verification.

The caller supplies nonnegative nondecreasing Unix time to every operation.
Expiry is checked, but trusting that clock, enforcing an absolute Job deadline,
cancellation, concurrent transport lifetime and funding remain caller work.

## Normal state and protection

Start emits AP-REQ with mutual/replay/sequence/confidentiality/integrity requested
and no delegation. One AP-REP must establish the context and supply an explicit
receive sequence. The mechanism checks the actual selected message-key enctype
and expected encryption-key length, retains metadata, drops the initiation
context, and emits an empty SASL continuation. One unsealed authenticated Wrap
offer is verified; selection is confidentiality only, with empty authorization
identity and `rrc=0`. Normal negotiation uses unsealed integrity Wrap by RFC 4752;
it does not permit unsealed application records. Outer transport SASL SUCCESS is
confirmed separately before application seal/open becomes callable.

The exact public API used is `InitiatorContext::{new,step,is_established,flags,
send_seq,recv_seq,has_acceptor_subkey,per_message_tokens}`, token
`{verify_wrap_unsealed,emit_wrap_unsealed,emit_wrap,unwrap}`, token `role`,
`crypto().enctype().{as_i32,ke_len}`, and `Verified::{seq,flags,message}`.
The `flags()` getter is requested flags, never peer-negotiated evidence. Unknown
or mismatched authenticated direction, sealed and acceptor-subkey flags are
rejected by exact equality; requiring a set AcceptorSubkey flag when one was
asserted is intentionally stricter than the candidate's permissive receive check.

Directional sequence counters are exclusively owned by the mechanism. Offer and
selection consume their first respective values; application records continue
them without reset. Checked overflow is terminal. Generated outputs consume send
sequence space once; partial/failed transport writes must call
`transport_failed`, and generated tokens must never be retried. This source does
not enforce single-use transport ownership of an `as_bytes` borrow.

## Bounds and terminal behavior

AP/control input is capped at 64 KiB before entering the candidate. Ticket and
principal guards precede AP-REQ generation; AP-REQ output is checked afterward.
No exact bound on all candidate internal allocations is claimed by that check.
Application plaintext is at most 16 KiB; absolute protected-token cap is 64 KiB.
For the fixed enctype-20 default sealed emitter, token size is plaintext plus
72 bytes: 16 header + 16 confounder + 16 protected header + 24 HMAC. Normal
four-byte layer offer/selection uses a 44-byte unsealed Wrap. These constants
must be re-audited on dependency/source change.

Local effective receive maximum is therefore 16456 protected bytes, advertised
in the selection; advertising 64 KiB while rejecting its larger plaintext would
misstate capacity. Peer raw 24-bit maximum is retained separately. Effective
send maximum is the minimum of peer raw, 64 KiB and 16456; a maximum unable to
carry one plaintext byte is refused. Checked sizes are verified before seal/open
allocations, and candidate output lengths/payload bounds are checked afterward.
This bounds admitted record sizes, not peak retained allocation or allocator OOM.

Every operation error or close is terminal. The first fixed `Failure` is retained
and later calls cannot replace it. Public error display omits all upstream text
and secret data. Secret-owning mechanism/token/plaintext types have neither
Debug nor Clone. Termination drops context, tokens and metadata references, but
ordinary Drop is not zeroization, resource quiescence or production acceptance.

## Remaining source and production gates

The candidate's private key/context owners are Vec-backed and lack a public wipe
operation. Its `per_message_tokens()` constructs/derives ContextKey before the
public selected-enctype getter is available. Thus this source rejects a disallowed
selected context before SASL/app wrapping, but cannot prove that no transient
non-20 derived key was computed inside that call. Controlled source guards and
zeroization remain production blockers; they are not silently waived here.
Also unqualified: candidate DER/crypto allocation accounting, all secret copies,
normal peer interoperability, framed Hadoop adapters, full I/O task drain,
HDFS authorization/source revisions, native vault handoff, app integration and
artifact confinement. A compile pass alone would establish API/type compatibility.

Primary source: `krb5` v1.0.0 commit
[`cfb5cae9561349eb4067015c60421977cfd066de`](https://github.com/ddalton/krb5/tree/cfb5cae9561349eb4067015c60421977cfd066de),
especially [initiator.rs](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/initiator.rs),
[token.rs](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/token.rs),
[profile.rs](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/profile.rs),
and [RFC 4752](https://www.rfc-editor.org/rfc/rfc4752.html).
