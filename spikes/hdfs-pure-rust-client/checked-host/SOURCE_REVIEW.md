# V3 checked Host provider static review — 2026-10-28

This review covers selected production source only. No compiler, entropy, crypto, authentication, fixture, Docker, test, malformed/fault/replay/tamper/stress/sanitizer operation was run. No stopped SASL tree was inspected. Original test/testdata bytes were treated as opaque inventory; a few adjacent cfg(test) identifiers/snippets incidentally appeared in mixed production listings and were not used as semantic evidence. Frozen source and repository files were not edited by this review.

## Source identities

Provider: `/private/tmp/prisena-krb5-owned-rng-draft-20261028`. Handoff SHA256 `7ef3acac4e041c5cbc0c95408141ed7ca439648b8b9245a6cdd77ccb7c77aa41`; all 20 explicit handoff file facts were independently checked for byte length, SHA256 and mode by read-only Python. This check did not execute the source verifier or certify all remaining inventory entries.

- `checked-client.patch`: `3b4f1845454b3fceaa7d91d991e97f764dd94b5ffc4188f62a4e94fc9c56cc60`.
- `source-inventory.json`: `d5665fca34449331e3a4ee8fbee5a37e729832a4a9bc85912807fc4287dcef3b`.
- `src/client/host.rs`: `e5e5fe8b331aec9e122c302c588f19b3d6230525ec3d960db78e4a54e1c66b9c`.
- `src/client/host/wire.rs`: `075080825f3c0a8cff3152f6a698e0425f1ab6b834005251761a58bdbcc7aaa2`.
- `src/checked.rs`: `5b6764ca7f73f8f93b83e8fb2c9aabe33bf450f22fc043ec88bdddb547a3169b`.
- `src/checked/encoded_size.rs`: `a2e7b5f93aae9b6d14c988b654fd4baf4017b624c061462467eff8ff4e13db4e`.
- `src/client.rs`: `8ef7a24acdb2338eafcc062edb4d611c4164d601ee5e47cc88eed9b7eaab56b6`.
- `src/initiator.rs`: `32c903633ee6798e17740d8e48e260513a43bd92f6abbb87deb2304e0b0716a4` (bound by RNG source facts).
- `src/profile.rs`: `52001268a23ddd538cf21d6ead534123f686d40547707ba93e3a0551ea40fe21`.

Also read the previous finite ownership report `/private/tmp/prisena-hdfs-rust-provider-ownership-audit-20261028.md`, provider README/manifest/verification script/RNG source facts, and selected production definition spans in key.rs, net.rs and token.rs.

Normal caller reviewed from `/private/tmp/prisena-hdfs-checked-provider-integration-draft-20261028`: mechanism.rs; auth/Funding/HostIo; NN/DN connect, handshake, protected records, their literal caps and public returned-output boundaries. This caller draft originally targets V2; its compiler results are not V3 runtime evidence.

## Result and exact limits

No new blocking selected Host/checked DER correctness defect was found in this static review. HostAcquisition validates borrowed client/key/service/request bounds before its working reservation and first principal copy. Its private Net directly owns no socket/resolver/profile/cache path, intercepts each bounded exchange, preserves first failure and monotonic wall/deadline checks, performs borrowed complete request/reply and decrypted-inner checks before materialization, and returns only independently paid checked service members. Private TGT and keytab remain local to acquisition. Permits are declared after dependent members so fields release before those payments.

Strict imports check complete Ticket identity, actual type20 Ticket/session metadata and 32-byte session keys, nondelegatable flags and validity. new_checked adds complete initial combination preflight before entropy/Authenticator encoding and checks actual output again. AP-REP preflight precedes selected decryption and materialization; actual encryption and optional acceptor subkey are type20/32 bytes, ctime/cusec are echoed, failures terminal. Generic KdcClient/Credentials APIs are not authority substitutes.

The selected V3 entropy sites use fallible OsRng for nonce, initiator sequence, random key and confounder. Private BTreeMap avoids RandomState TLS seeding. Key/confounder buffers gain wiping ownership before fill. This source observation does not prove OS/libc internals, error allocation or complete secret-copy erasure.

Encoded-size bounds match the selected actual recipe: maximum-width nonce/sequence/microsecond INTEGERs, type20 16-byte confounder plus 24-byte HMAC, 24-byte no-binding/no-delegation GSS checksum, subkey, explicit DER wrappers, exact existing PA dimensions, and 15-byte KerberosTime contents supported by CheckedTime and now+lifetime upper bounds. AS message10 versus size helper's message12 both fit the same one-byte INTEGER payload. Field Ticket limit remains64KiB; exceeding a containing64KiB control/request frame is an explicit combination refusal.

## Independent normalcaller context/token quote

Let B=65536. The draft mechanism enforces control<=B, app plaintext<=16384, sealed token<=16384+72, one exclusively mutable mechanism, exact44-byte negotiation records, and no record history. NN/DN callers serialize calls; pending plaintext is retained in the connection. Protobuf Fields has<=512 borrowed members per parse. Type20 keys are32B; ContextKey owns twelve24/32/24-byte key vectors (320 key bytes), with bounded derivation backing. Existing source-only requested-backing quotation supplies the initial encoder family; V3 preflight tightens its admitted combination and OsRng removes the previously identified selected TLS owner.

A deliberately additive conservative enclosure for each selected normal connection is:

| Family | Enclosure |
| --- | ---: |
| Initial checked AP-REQ DER/Authenticator/Ticket-copy/framing staging, at most ten generous2B derivative slots |20B|
| AP-REP ciphertext/plaintext/checked materialization and caller control overlap |4B|
| Context/subkeys, twelve derived-key vectors, KDF and bounded error/header scaffolding |2B|
| One bounded protected record's crypto/rotation/output overlap |4B|
| NN/DN normal handshake retained control messages/wrappers/borrowed Fields backing |8B|
| Pending plaintext and bounded record framing overlap |4B|
| Additive total |42B = 2,752,512 bytes (2.625MiB)|

Thus reserving64B=4MiB **before** Mechanism::start and retaining one real caller Permit through the private connection's dependent-field Drop is a defensible selected requested-storage enclosure with headroom. This is a source quote, not measured peak/RSS, allocator usable size, application aggregate/account-zero proof or universal bound on the provider's generic APIs. It pays no returned file/range Vec after that connection is destroyed; output ownership must remain separate. It also does not pay acquisition/service credential ownership a second time or replace those payments.

Construction/error lifetime matters: a separately local initial OutboundToken can outlive a partially constructed Self if handshake fails. If Permit is already moved into Self, execute `let result = self.handshake(initial.as_bytes()); drop(initial); result?;` before returning an error or dropping Self. Keep Permit LAST after mechanism, pending and other dependent fields. Earlier connect errors are safe only if local Permit was declared before mechanism/token creation. A connection-held payment cannot certify arbitrary public callers retaining tokens outside that connection.

## Remaining limits

- Provider generic Reply/Funding and concrete IO/runtime/logging implementations are separately owned/funded; the library trait cannot prove them.
- Caller actual source-scope counter, stop/join, final receipt, private Reader handoff, vault/native app and macOS acceptance remain unverified here.
- The earlier16MiB acquisition quote is requested storage, not a complete allocator/account proof; this review does not relabel it.
- All original provider crypto tests and excluded fault/replay/tamper/stress/sanitizer work remain unexecuted. Compilation and normal Linux Docker success, if subsequently obtained, establish only their exact finite cohort.

Root's actual new lease edits are pending the separate short follow-up below.

## Follow-up: actual independent-worktree lease edits

Read-only review of `checked-host/src/{auth,nn,dn,main}.rs` in the independent worktree confirms the intended source fix:

- Auth::connection_payment reserves a fresh4MiB from the same real bounded Funding ledger before each call to NN connect or DN read. main passes an owning Permit, not a detached successful callback.
- NN and DN store `_payment: Permit` as their LAST field, after mechanism/pending buffers and other dependents. Early errors before moving the parameter into Self leave that parameter alive while later locals drop.
- Both connect paths collect the entire post-construction handshake outcome, explicitly drop the separate initial OutboundToken, then poison/propagate error. DN also puts post-construction peer/socket-option checks inside that collected result, so those checks do not accidentally return before initial Drop.
- On success NN holds its payment until NN close/drop. Each DN read holds its connection payment through read completion and connection fields' Drop; sequential calls do not accumulate live connection payments. main's full/range Vecs escape these calls and remain explicitly outside the4MiB context/control quote.

No additional blocking defect was found in this lease-lifetime source review. Root reports compilation passed; this reviewer did not compile or execute it. No runtime/account-zero/allocator/erasure claim follows from this inspection.

Actual file facts at review time:

- `auth.rs`: 13303B, SHA256 `3b38542767b09bac4e2437abdffcaed65be0a0dbce76730983502104053cb784`.
- `nn.rs`: 28374B, SHA256 `37fb54f531b37affe573c49d38e1f3e4f828a3610344f084ed8a46bb502fa140`.
- `dn.rs`: 26632B, SHA256 `fd649a2741bf91101d3c35ee7f6f9812560c63cc703fb9a1047112a3dfacb96c`.
- `main.rs`: 9156B, SHA256 `182b52069cc543880f36d8423dcf46c855fa235ae6240e2827abd800ebf46aa9`.
