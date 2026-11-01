# FTPS Driver and captured copies

The NamespaceDriver browses under ADR-0236/0241. `FtpCaptureTransport<C>`
implements the separate ADR-0242 capture seam over that installed Driver's
control/TLS, socket meters and cleanup code. Application Open wiring and
native acceptance belong to WP12f/WP12h.

## Binding permits

WP12f must reuse the installed browsing `Arc<FtpDriver<C>>`; it must not
construct another Driver for capture. The caller first awaits
`driver.acquire_operation_permit(&stop, reservation_deadline)`, then passes
that move-only `FtpOperationPermit` to
`FtpCaptureTransport::new(Arc::clone(&driver), permit)`. The constructor
refuses a token from another Driver pool, even for an equal Binding.
Browsing and capture therefore share the same two-operation Binding pool.

The adapter is one-shot. Prepare consumes the token once and the operation
holds it until both sockets close and cleanup finishes. An unexited DNS
resolver takes over the token and releases it on actual exit, including
when its quarantine owner is dropped early. Drop the adapter after the
kernel returns; this also releases a token when an early kernel refusal
never called prepare. Capture never acquires another permit internally.
The caller still owns the copy's quota, memory and concurrency reservations.

## Protocol and bounds

TYPE I must answer 200 before MLST/SIZE. MLST must report a regular file,
size and modify; missing modify is refused with `captureWitnessUnavailable`
under ADR-0242 items 4/7. There is no MDTM fallback. Malformed values are
protocol errors. MLST's approximate size is compared independently of
exact SIZE, and a complete bounded unique fact is hashed for comparison.
One EPSV/RETR transfer starts at zero, with no REST or reconnect. Its TLS
session must resume the verified control session and retain the pinned
leaf. TLS close_notify/EOF precede 226/250 and the final observations.

The measured 64 KiB read buffer is narrowed to `max_write_bytes`; every
write is awaited once to completion. Existing per-step, wall and cleanup
bounds still apply.

**D8:** `CIPHERTEXT_ALLOWANCE_FACTOR = 2`, adopted under the owner's
2026-10-31 delegation; WP-P measurement may revise it. After the actual
data handshake input H0, total data-socket input is bounded by
`H0 + 2 * sink.limit() + handshake_input_bytes`. This also bounds padding,
empty records and automatic TLS traffic. One plaintext look-ahead byte
detects growth at SIZE/the cap and is never accepted by the sink.

## Capture failure mapping

These choices use the frozen a0 `CaptureFailureCode` set; no new code or
WebView type is added. Details retain only literal step labels, codes and
I/O kinds, never server text or object identities.

| Condition | Capture code | Basis in a0 |
| --- | --- | --- |
| Locally unsafe CR/LF/NUL/IAC path | `unsupportedPath` | The target cannot be represented safely |
| Original Binding revoked at acquisition or stopped as revoked | `revoked` | Connection revoked or deleted; preserve the registry's cause |
| Locked/missing/unusable credential | `credentialUnavailable` | Material unavailable at acquisition |
| First contact or changed control certificate | `trustChanged` | A confirmed pin is required |
| Data certificate mismatch, no resumption or refused PROT P | `captureTlsNotQualified` | The TLS profile cannot supply a copy |
| Any EPSV 5xx; RETR 5xx other than 530/550 | `protocol` | Protocol/profile refusal, after local path validation |
| RETR or pre-observation 550 | `sourceUnavailable` | FTP 550 is ambiguous missing/denied |
| RETR or pre-observation 530 | `sourceAccessDenied` | Access denied on the authenticated control connection |
| Final MLST/SIZE missing or denied | `sourceChangedDuringCapture` | The final observation no longer matches |
| MLST size/modify absent | `captureSizeUnavailable` / `captureWitnessUnavailable` | Required evidence is missing |
| MLST size/modify present but malformed | `protocol` | Malformed protocol, rather than absent evidence |
| Ciphertext allowance exhausted | `protocol` (`ftps.cipherBudget`) | Protocol input bound exceeded; no authenticated truncation or plaintext size excess was established |
| TCP FIN without close_notify; completion 426/451 | `captureIncomplete` | No authenticated successful stream completion |
| Exact stream short/long, or different final facts | `sourceChangedDuringCapture` | The observed exact source length/facts changed |
| Advertised size over cap or stream past cap | `captureTooLarge` | The per-copy plaintext size cap was exceeded |
| Capture wall / individual wait timeout | `captureDeadline` / `endpointUnavailable` | Whole-capture deadline / step availability |

## Verification

`retrieve_tests` uses the real client and scripted TLS server for design
correctness. Shared application FTPS tests cover acquisition-cause mapping
and fake-server compatibility. First contact refuses before credential
acquisition. The ignored container matrix and its offline Python
orchestration tests are documented in
[`spikes/storage-browser-ftp/README.md`](../../../../../../spikes/storage-browser-ftp/README.md).
The change-fixture progress callback only notifies a worker; Docker runs
on a blocking worker, which is joined. A test-only gate after all writes
and completion waits for that mutation before the real final MLST/SIZE.

Cancellation cleanup has a synchronized path (ABOR, NOOP sentinel, QUIT)
and a retirement path when the control stream fails or cleanup admission
is refused (ADR-0236 item 7). Both release the connection and retain the
canceled failure; neither publishes a copy. The capture harness checks
those semantics and bounded spending, rather than requiring three calls.
Its test-only trace records codes, sanitized errors, traffic counts and
retirement so a peer closure can be distinguished from a reply-order bug.
