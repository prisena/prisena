# Normal RFC 4752 fixture: source-qualified specification

Prepared 2026-10-27 for the finite controlled-JDK prototype. Research/static reads only; no new fixture, compiler, credential, service or authentication execution. Root requested this note outside the repository and remains the execution gate.

## Normative mechanism sequence

Use the retained Kerberos contexts. Require integrity, mutual authentication, sequencing and confidentiality. Explicit principal-name import is permitted here because both fixture endpoints know that name type in advance. Channel bindings remain null. After a final server GSS token, consume it at the client and deliver the resulting empty SASL response before the layer offer.

| Step | Sender and cleartext | Operation |
| --- | --- | --- |
| Offer | Server: `04 || u24be(serverReceiveMax)` | Server wraps without confidentiality; client unwraps exactly four bytes. |
| Select | Client: `04 || u24be(clientReceiveMax)` | Client wraps without confidentiality; server unwraps exactly four bytes, verifies the offered selection and authorizes the identity. |
| Data | Either sender: public 32-byte message | Wrap with confidentiality after successful negotiation. |

Layer bits are `01`=none, `02`=integrity, `04`=confidentiality. Maxima are unsigned three-byte network-order values; each limits the opposite sender's protected output, not plaintext. Unknown bits are excluded. Successful unwrap requires no supplementary status. These protocol facts come from [RFC 4752 §§3.1–3.3 and 5](https://www.rfc-editor.org/rfc/rfc4752.html#section-3.1).

The absent authorization suffix requests the identity associated with the credentials. The fixture must explicitly authorize its actually checked GSS source principal as itself; SASL does not define a universal principal-to-user mapping. Indicate success before application data. One application record is `u32be(token.length) || token`; its negotiated limit covers the token, excluding the four-byte prefix. These identity/outcome/framing rules come from [RFC 4422 §§2, 3.4.1, 3.6–3.7](https://www.rfc-editor.org/rfc/rfc4422.html#section-3.4.1).

## Concrete fixture choices for Root

The following are fixture choices, not additional RFC requirements:

- Offer only `04` and require selection exactly `04`.
- Suggested distinct limits: server receives at most 65,536 bytes, client at most 32,768. Offer bytes are `04 01 00 00`; selection bytes are `04 00 80 00`. Both fit the existing 64 KiB token ceiling and unsigned 24-bit fields.
- Selection has no fifth byte and no authorization-identity terminator. The server derives the default authorization identity from its actual live context source name and checks the pinned fictional client principal.
- Reuse the exact same client/acceptor objects and their explicit Subjects for handshake, offer, selection, metadata and application message. Preserve actual names, side, Kerberos OID and safe service checks before and after; preserve the controlled metadata's actual 20/32/key-role/flags/no-held-delegation checks. Do not call acquiring delegation getters.
- A normal in-memory challenge/response fixture can account for the final empty response explicitly without calling `acceptSecContext` again on an already established context. It must not equate GSS establishment alone with completed layer negotiation.
- For the single application message, retain the previous public literal bytes 0 through 31 and acceptor-to-client direction. Encode and decode the one normal length-prefixed record exactly; compare the recovered public bytes. Do not log/hash/export protected tokens or add adverse cases.

## Public JDK API basis and checks

The already inventoried OpenJDK sources are at official commit `20a272cada273ceeec432dc027ddb62a93304143`:

- [GSSContext.java, lines 545–577](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.security.jgss/share/classes/org/ietf/jgss/GSSContext.java#L545): `getWrapSizeLimit(qop, confReq, maxTokenSize)` returns a plaintext bound for the same requested parameters and protected-token ceiling. Before the application wrap, require `sameSender.getWrapSizeLimit(0, true, peerReceiveMax) >= 32`, then independently require the actual returned token to fit that peer limit and the local 64 KiB ceiling. For the four-byte negotiation plaintext, an optional analogous control-token bound uses `getWrapSizeLimit(0, false, controlCeiling) >= 4`. This call does not establish QOP availability or provider allocation bounds.
- [GSSContext.java, lines 579–618 and 671–705](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.security.jgss/share/classes/org/ietf/jgss/GSSContext.java#L579): byte-array wrap/unwrap return the protected/recovered bytes; the caller transports the token and examines actual per-message properties. Successful unwrap verifies the embedded MIC. Do not use deprecated stream overloads.
- [MessageProp.java, lines 28–45, 82–108 and 134–181](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.security.jgss/share/classes/org/ietf/jgss/MessageProp.java#L28): use a fresh `MessageProp(0, false)` for each negotiation wrap; require actual `privacy=false`, QOP 0. On each unwrap, inspect the actual returned privacy/QOP and all four supplementary flags (duplicate, old, unsequenced, gap), requiring them clear. For application wrap use `MessageProp(0, true)`; both actual wrap and unwrap must report privacy true, QOP 0 and clear supplementary flags. Do not replace observations with the constructor request values.

Local source SHA-256 identities: GSSContext `05e36321a378040c634230c5dd0f45f2ab6249ca439c780892b658612f6afc94`; MessageProp `797b2120134f7a86d098fde06eef0cf79067c7ee064c34eb3dc64915e4743061`. Their preserved source headers and the existing finite source/legal inventories remain authoritative; these paths are not a complete JDK source or installed-binary equivalence claim.

## Result boundary

A successful future run would show this one manually driven normal mechanism exchange, default self-authorization, directional max-buffer handling and one framed confidential public message on the metadata-observed contexts. It would not qualify stock `SaslClient`/`SaslServer`, Hadoop RPC/DataNode interoperability, ordinary-client coexistence, application admission, production credential transfer, every key role, allocation/funding, native closure, malformed/adverse behavior or the preserved stopped validation. An empty default authorization identity is not permission to impersonate another identity. No runtime result is claimed by this note.
