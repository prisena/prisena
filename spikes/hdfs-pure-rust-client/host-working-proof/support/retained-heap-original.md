# Controlled Host workspace correction — proposed source bound

Status: **candidate, not adopted or runtime-qualified**. The repository provider and its published source inventory are unchanged. The candidate is a complete copied source tree with a three-production-file delta; its original copied inventory is deliberately not described as valid for the delta. A new immutable inventory/patch/build cohort is required before adoption. See `PHASE_OWNERS.md` for the original deterministic 16 MiB quote incompatibility and the audit-scope incident.

## Fixed total and correction

The selected **total** Kerberos owner remains 16 MiB. The candidate changes only the internal workspace component reservation to 4 MiB after the source calculation below; service collection and each checked service credential remain separate original permits, with the original drop ordering. No output is reclassified outside the total, no permit is released while its owner is live, and no allocation is represented merely by renaming a reservation. A correct controller can still reject a large collection/Permit/caller/context combination earlier; not all published field maxima are promised to coexist.

The complete `run` future now has a compile-time 128 KiB inline-layout gate for each actual monomorphization. `F::Permit` is at most1 KiB and `HostAcquisition` at most4 KiB. Existing concrete callers need to instantiate those gates in a production codegen build; a generic library check alone is not that evidence. Public/private type bounds and 64-bit String/Vec layout premises are also const-asserted. These are requested/source layout checks, not physical stack-size, allocator usable-size, RSS, allocator metadata, secure erasure or external producer join claims.

## Selected constructor arithmetic

`der-requested-layout-upper.py` is a static arithmetic transcription of production constructors, not a Kerberos encoder and not a test/auth/crypto execution. The JSON output records impossible simultaneous worst-field combinations as safe uppers. It uses exact Rust1.98.1 source premises, separately checked against16 source hashes from the existing complete source inventory in `std-source-inputs.json`:

- `Vec::with_capacity`, byte `to_vec`, String clone and slice clone request exactly the requested length/slot layout on the selected Global path. Element deep clones are additional rows.
- `der::tlv` requests `content.len()+6`; all selected content lengths fit below `u32::MAX`, so its complete encoded bytes fit that backing without growth.
- `parts.concat()` requests the exact sum of child lengths. Each `cons` therefore counts the original child constructor costs, a new concatenation buffer, and the new TLV output. The temporary concat and output overlap.
- Mapped borrowed slice `collect::<Vec<_>>()` uses its TrustedLen exact upper; it does not inherit an owning IntoIter buffer. Principal construction over the fixed array likewise has exact length. Generic filtered collect appears only in the one-element enctype selection and empty SPAKE selection and is budgeted separately.
- Push-backed field arrays use the actual initial vector length followed by the pinned `max(2*capacity, required, min)` growth; **all** old and new requested backings are summed. This is stronger than only the final/live capacity.
- The model uses eight 255-byte principal components plus a255-byte realm, deliberately ignoring the stricter combined canonical1024 bound. It uses a full65536-byte TGT ticket even though the complete final TGS request then exceeds its independently admitted64 KiB combination bound.

| Constructor group | All requested backing bytes, summed through one construction |
| --- | ---: |
| AS timestamp DER, its EncryptedData DER and complete AS request tree (timestamp +4096-byte cookie + informational PA) |87,376|
| TGS Authenticator DER |25,470|
| TGS AP-REQ DER including copied full TGT ticket |415,770|
| TGS body/PA/final KDC request tree |781,743|
| **Complete one-TGS DER upper** |**1,222,983**|

Nested crypto backing, parser/credential allocations, time formatting and non-DER vector metadata are separate below. The request body's cost is already included by the final request tree and is not charged again. Earlier TGS temporary trees drop before the next iteration; only the private TGT and independently paid output members survive. AS rounds are serial; previous round local request/reply/parser owners drop before the next round, while preauth/cookie/key retained across rounds is separately included.

## Common working ownership upper

The table deliberately adds a complete TGS encode allocation history to a complete reply/decrypt allocation history even though several owners no longer coexist. It does not sum histories across all65 services or8 AS rounds, which would be cumulative traffic/work rather than live ownership. `workspace-bound-proposed.json` supplies the exact integer sum.

| Component | Bound and source basis | Bytes |
| --- | --- | ---: |
| One complete TGS DER construction | Above; all intermediate payload and typed-slot backings |1,222,983|
| Private TGT retained from AS | Ticket65536 + two decoded principals (each 8×255+255 +(4+8)×24) + session key32 |70,734|
| Checked direct reply copy | Caller complete response preflight caps this new provider copy to64 KiB; caller's original response is a separate simultaneous funded owner |65,536|
| Outer parse | Three independent worst64 KiB copies: Ticket, temporary discarded Ticket cipher, outer cipher. Two decoded principals. PA bytes16384 plus sum of grow-backed slots(4+8+16+32)×32 |220,078|
| Decrypted reply | CTS clones ciphertext-minus24, drains16 without releasing capacity; charge full64 KiB |65,536|
| Inner materialization | One new decoded server principal2583 and32-byte key. Client/Ticket **move** from outer KdcRep, not extra copies |2,615|
| TGS retained checks | Ticket-server Principal clone (8×255+255+8×24), PA bytes16384 and cloned exact32-slot backing32×32 |19,895|
| Initial / per-TGS setup | Expected TGT Principal564; AS exchange temporary TGT564 and as_rounds clone564; one ServiceKey principal/realm/key/80-byte slot <=2414; KdcClient realm255 and constructor/replacement enctype+default-SPAKE backings<=68; temporary key lookup client-name2047 plus32-byte key; filtered enctype backing16; retained long-term key copies96; TGS-only PA tuple backing32 and same-realm KdcClient clone<=263. Even summing these mutually exclusive AS/TGS owners is <=6915, below8192; Keytab is gone before TGS, so including it overcounts |8,192|
| Crypto wrapper backing | TGS encrypted Authenticator<=2466, checksum48, two derived keys56, KDF messages14 per derive, decrypt key/HMAC intermediates; fixed128-byte allowance for each of ≤16 selected derivation/HMAC steps plus full2466 output remains <16 KiB. Plaintext already above; fixed AES/HMAC states below |16,384|
| Successful chrono formatting | At most two selected time encodes during TGS (request and authenticator), one during AS plus timestamp preparation. Each fixed UTC15-byte format's requested backings is <=128 including its DER TLV;1024 conservatively includes those and an extra format |1,024|
| Error values/format transition | Fixed messages and integer formatting, bounded1024-byte peer error text, selected Principal Display payloads (at most two8×255+255+7 identities), and at most two nested fixed DER/crypto context formats. Independent source review bounds at most two Principal displays: each<=2303 B plus128 literal and40 integer bytes stays below8192. String old+new growth <3×8192=24576; two name joins2×2047=4094, retained peer text1024, nested DER error transition768 and crypto error512 total30974 B, below64 KiB. `ClientError` is mapped by class and is not formatted by Host; `From<DerError>` moves its String. Time parse error transition has separate source upper256 within this allowance |65,536|
| Complete selected run future | Const gate128 KiB on the **complete concrete returned run future**, including nested AS/TGS/external-exchange future inline storage; charge twice for source construction/return overlap. The check helper borrows the future and adds no by-value future parameter |262,144|
| Synchronous fixed Rust values | Conservative source-layout allowance for fixed parser field arrays, recursive preflight (depth<=16), bounded DER header/vector descriptors, fixed crypto block/HMAC state and formatting cursors. Does not assert compiler stack-frame or allocator internals. See remaining proof note below |65,536|
| Acquisition wrapper + its payment value | Owner const<=4096, payment const<=1024;8 KiB covers both conservatively |8,192|
| **Combined conservative proposal** | Excludes only separately owned/paid caller/output objects listed below |**2,094,385**|
| Proposed original workspace reservation | Retained by acquisition owner through actual retirement |**4,194,304**|

The currently unresolved proof in this table is the synchronous fixed-value call-chain census; the independent source review now supports the error upper30974 B within its64 KiB allowance; these must receive independent source scrutiny before treating the table as a completed proof. The large remaining margin is not a replacement for that scrutiny. Compiler layout assertions prove named/instantiated Rust objects, not machine stack spill/frame sizes. This proposal deliberately makes no allocator/RSS bound.

## AS-specific alternatives

AS request construction is <=87,376 B. Its successful reply uses the same upper for outer materialization/decrypt/inner credential ownership. `verify_enc_pa_rep` additionally copies one bounded PA list (16384 payload +1920 growing slots), a24-byte checksum and fixed crypto intermediates; these together with retained preauth/cookie and its per-round clone fit an additional65536-byte AS-only allowance. Substituting87376 for the table's1222983 DER row and adding that65536 yields an AS upper1024314 B, below the proposed TGS upper2094385 B. This is an explicit alternative sum, not a claim each AS row individually matches a TGS row.

The PREAUTH_REQUIRED alternative replaces successful outer Ticket/cipher objects with `KrbError` text<=1024 and e_data<=65536; method values<=16384 with growing backing<=1920; at most two distinct ETYPE-INFO lists of16 entries, each salt<=1024. With `SaltInfo<=64` compile-asserted, original parsed vectors cost at most2×(4+8+16)×64, merged exact-size extends at most(16+32)×64, all salt payloads32×1024, then one selected salt moves and the keytab32-byte key copies. Cookie<=4096, timestamp/cookie preauth backing and cloned next-round PA backing fit an additional16 KiB. This alternative is below the successful-reply+TGS-encode table. No password KDF, FAST, OTP, PKINIT, SPAKE or referral is entered by this immutable Host construction.

## External callbacks and all retained owners

The candidate removes the two reachable AS tracing subscriber calls only for `prisena-host-acquisition`: informational-preauth compatibility retry and encrypted-timestamp selection. Those callbacks can otherwise allocate/retain without a provider-owned finite payment. All remaining client logs belong to excluded DNS/network fallback, configured FAST, PKINIT, active SPAKE or OTP branches; the selected KdcClient has empty endpoint/profile/realm maps, FAST=None, groups=[], and keytab Secret. `checked_direct` intercepts actual exchange, so send/DNS/UDP logging is not entered. Fixed FailureDiagnostic remains.

`HostIo::checkpoint/exchange` and `HostFunding::reserve` are required caller seams. Their complete concrete owners must have original paid bounds: raw vault keytab/config/subset, the **simultaneous** original reply payload (<=64 KiB), socket/task/controller metadata and any allocator inside the callback. The run layout gate covers inline embedded future fields but does not pay an arbitrary pointer's heap target. A caller cannot satisfy this by returning an unbounded owner or by hiding budgeted metadata inside a fake-success callback. The original reply and copied provider reply overlap; neither can be dropped from the total Job/aggregate account. If selected policy treats preparation/reply under the Kerberos sublimit, charge them there as well; this candidate never grants an exemption.

Service output import retains its separate `ticket.len()+32+16384` payment. Two cloned principals need at most2×(8×255+255+8×24)=4974 bytes; the16 KiB overhead dominates those and fixed wrapper/drop metadata. Vec member backing is paid exactly `count * size_of::<FundedService<Permit>>()` before reserve; it cannot be inferred solely from count or ticket payload. Both permits remain last-drop owners. Collection/service quotes (at most5,326,880 plus actual member backing), auth preparation256 KiB, and later NN Context quotes still compete inside the caller's original constraints; none creates new headroom. Actual caller compilation, complete source inventory, review, production checks, normal integration and native acceptance remain separate gates.

## Direct lint and concrete caller compilation

The dependency-only `cargo clippy -p krb5` commands reported Fresh and did not dispatch a new driver even after lint flags changed; they are not used as proof of provider lint. A real locked production compile through explicit Rust1.98.1 `clippy-driver` found one existing `collapsible_if` in host/wire.rs. The candidate applies its equivalent condition collapse and the same actual strict driver then passes. No lint suppression or manifest/dependency substitution was used. A separate attempt to make the original provider a workspace member hit offline resolution of unselected optional crypto-bigint; the failed logs remain and no fake dependency was supplied.

A NEW copy of the frozen actual HostAccess core21 source files and NN6 source files is byte-identical to its input, with manifests only redirecting provider/NN paths. `cargo build -p prisena-core --lib` completed codegen for that actual concrete HostIo/Permit/auth/NN graph. Its530 registry identities match the application lock. This instantiates the candidate generic layout gates on the real Host draft, without invoking functions, auth, network or tests. It is a source compilation snapshot, not the actual full application cohort or runtime acceptance.
