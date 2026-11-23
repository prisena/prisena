# Programmable S3-compatible loopback endpoint

A test endpoint for Storage Browser scenarios that need S3 failures on
demand. Its original scope includes WP3, WP7 steps 4, 5 and 7, and WP9 in
[Local Acceptance](../../docs/LOCAL_ACCEPTANCE.md#storage-browser-owner-session--all-pending-work-packages).
It extends the slow server of the
[#912 WP3 comment](https://github.com/prisena/prisena/issues/912#issuecomment-6497124428).
Python standard library only; it is not part of the application, its
workspace or its dependency policy. The server and object-read tests were
restored from
[`71f2d41a1`](https://github.com/prisena/prisena/tree/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-s3-fixture)
for the [S3 restart](https://github.com/prisena/prisena/issues/1095). The
restored verifier checks the child process and this run's scratch log
before sending control changes.

It listens on `127.0.0.1` only, never checks a signature and never records a
header value: the request log keeps only whether a request was signed or
carried a session token. Use synthetic credentials with it, never real keys.

## Run

```sh
cd spikes/storage-browser-s3-fixture
python3 -I s3_fixture.py serve       # S3 on 19084, control on 19085, stall on 19086
python3 -I s3_fixture.py ctl state   # from another terminal, while it runs
```

`serve` stays in the foreground; Ctrl-C or `kill` stops it. Options:
`--port`, `--control-port`, `--stall-port` (0 disables it), `--log` (JSON
lines, default `work/requests.jsonl`, ignored by Git) and `--wp3-delay`
(default 10 s). Each request prints an arrival line (`#N GET list …`) and
later its own completion line (`#N -> 200 … ok`). A held or slow listing
shows up at once; its completion line still appears after the client has
gone, because `ok` means the fixture finished writing, not that the client
read the answer. A second instance on other ports (for example
`serve --port 19094 --control-port 19095 --stall-port 0 --log
work/requests-2.jsonl`) gives a second endpoint whose rules are separate.

## Fixture connection values

Every Connection is **Custom S3-compatible** with **Signing region** and
**Default bucket region** `us-east-1` and **Path style**. The Base URL's scheme
must match the **Transport** (the form starts at **HTTPS · system trust**).

| Purpose | Base URL and Transport | Credential | Mount |
| --- | --- | --- | --- |
| WP3, WP7 step 4 | `http://127.0.0.1:19084`, **HTTP · cleartext** | **Anonymous** | bucket `wp3`, empty prefix |
| WP7 steps 5 and 7, WP9 | `http://127.0.0.1:19084`, **HTTP · cleartext** | a saved credential holding synthetic values (any value is accepted) | bucket `owner`, empty prefix |
| Connect deadline (WP9 step 4) | `https://127.0.0.1:19086`, **HTTPS · system trust** | as above | bucket `owner` |

The stall port accepts TCP and reads, but never answers: an `https://`
Connection to it never finishes its TLS handshake, so the client's
connection-establishment deadline runs out. Plain-HTTP connection setup cannot
be delayed from user space here: macOS answers a connection to a full listen
queue with a reset instead of leaving it waiting.

## Dataset

| Bucket and prefix | Objects | Typical use |
| --- | --- | --- |
| `owner/big/` | 5,000 | paging, several native pages, `page-cap` |
| `owner/dirs/d0/` … `d7/` | 8 × 120 | 6–8 observed windows at once |
| `owner/page500/` | exactly 500 | one 500-entry native page |
| `owner/meta/` | `a.csv`, `b.csv`, `c.csv` | names and metadata changed by `ctl` |
| `owner/names/` | 21 | spaces, `+`, `%`, XML specials, tab, CJK, emoji, NFC/NFD pair, 261-, 713-, 1024- and 1025-byte keys, raw `0xFF`, `0xE9` and `0x01` bytes |
| `owner/README.txt` | 1 | a top-level metadata-only file |
| `owner/oracle/prisena-demo.parquet` | 1 real object, 346,300 bytes | guarded native Parquet Open; fixed source below |
| `wp3/slow/late.parquet` | 1 | every listing under `slow/` waits `--wp3-delay`, as the WP3 server did |

Keys are listed in byte order. With `encoding-type=url` (what the opt-in
S3 Driver sends) keys, prefixes and `StartAfter` are form-encoded (`+` for a
space, `%2B` for a plus) and `<EncodingType>url</EncodingType>` is echoed;
without it (the legacy listing) keys are XML text and the three keys XML 1.0
cannot carry are left out (the log counts them as `skippedUnrepresentable`).

## Fixed Parquet read oracle

Only `owner/oracle/prisena-demo.parquet` has a body. Before starting any
listener, dataset construction reads at most 346,301 bytes from the fixed
repository file `test-data/prisena-demo.parquet` and refuses any size or SHA-256
mismatch. Its pinned SHA-256 is
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
The validated bytes remain in memory for that server instance; the strong,
quoted ETag is their SHA-256, and Last-Modified is the fixed dataset base time.
LIST, HEAD and GET share that size, ETag and time. This fixture's digest-based
ETag does not make arbitrary S3 ETags content hashes.

GET returns the exact file or one `bytes` range (closed, open-ended or suffix),
with 206, exact Content-Length and Content-Range for a range. Invalid,
unsatisfiable or multiple ranges return 416 with `Content-Range: bytes */346300`.
HEAD returns no body; a satisfiable Range changes Content-Length only, while
an unsatisfiable one returns 416. If-Match uses a strong ETag comparison (or
`*`) and takes precedence over If-Unmodified-Since; a failed condition returns
412 before range admission. An invalid date is ignored. These rules follow the
[S3 GetObject](https://docs.aws.amazon.com/AmazonS3/latest/API/API_GetObject.html)
and [HeadObject](https://docs.aws.amazon.com/AmazonS3/latest/API/API_HeadObject.html)
contracts. The oracle is unversioned and not multipart; explicit versionId or
partNumber requests return 400. Other conditional/caching features are absent.

Control refuses put/delete/rename of the oracle or rename onto its key. No
control request supplies a source path or body. Every other object, including
all synthetic `.parquet` names, stays metadata-only and GET/HEAD returns 404.
For the source-change smoke, start a disposable fixture with
`serve --allow-oracle-rewrite`. Its `ctl rewrite-oracle` command replaces the
in-memory oracle once. It changes one byte and the HTTP revision validators.
Restarting the fixture restores the original tracked bytes. The original
file and the default immutable fixture remain suitable for parity and
throughput checks.
For WP14 layout hints, ordinary metadata-only `ctl put` objects beneath
`t/_delta_log/`, `t/metadata/`, `t/schema/` and `t/.hoodie/` remain sufficient;
these names do not gain read or table-Open authority.

## Control

`python3 -I s3_fixture.py ctl [--control-port N] COMMAND`:

| Command | Effect |
| --- | --- |
| `state` | ports, outage, held responses, rules, bucket sizes, log path |
| `add KIND [options]` | add a rule (below) |
| `clear` | remove every rule |
| `release` | release every held response, the `wp3` delay included |
| `rewrite-oracle` | replace the in-memory oracle once in an opted-in fixture |
| `outage on` / `outage off` | close the S3 port (connections refused) / bind it again; data, rules and log stay |
| `put KEY [--size N]`, `delete KEY`, `rename KEY NEWKEY` (`--bucket`, default `owner`) | change objects; `put` on an existing key changes its size, ETag and LastModified |
| `mark [LABEL]` | write a marker into the log and print its sequence number |
| `log [--since SEQ] [--limit N]` | request records after a sequence number |
| `stats [--since SEQ]` | requests, LISTs by bucket/prefix, statuses, signed requests, rules used, stall connections |

The same operations are JSON over HTTP on the control port (`GET /state`,
`/log`, `/stats`; `POST /rules`, `/rules/clear`, `/release`, `/outage`,
`/objects`, `/mark`).

## Rules

A rule applies to matching LIST requests by default until `--count` runs out
or `clear`. `--op head` selects HeadBucket. `--op get-object` and
`--op head-object` select the corresponding object operations, and
`--op any` includes all operations. `--bucket` and `--prefix` (the
request's prefix starts with it) narrow it. Every response kind forms one
family and each modifier its own; for a request, the newest matching rule of
each family applies, and only an applied rule spends its count. Adding a rule
replaces an existing one of the same family and the same scope (op, bucket,
prefix); `add` reports what it `replaced` and which older overlapping rules it
`shadows`. Give temporary rules a `--count`, and reset with `clear`, `release`
and `outage off` before a step that needs a normal endpoint: `state` then
shows `"rules": []`, `"outage": false` and `"held": 0`.

| Kind | Options | Response |
| --- | --- | --- |
| `hold-headers` | `--seconds S`, or none to hold until `release` | waits before the status line |
| `hold-body` | as above | sends the headers and half the body, waits, sends the rest |
| `status` | `--code C`, `--retry-after V` | S3 error XML with that status (401 `Unauthorized`, 403 `AccessDenied`, 429 `TooManyRequests`, 500 `InternalError`, 503 `SlowDown`). `V`: digits are sent as seconds, `date+N`/`date-N` as an HTTP-date N seconds ahead or ago, anything else literally (an invalid header) |
| `malformed` | `--variant truncated\|wrong-root\|doctype\|bad-truncated\|token-mismatch` | a 200 whose XML is cut in half, has another root, a DTD with an entity, `IsTruncated` `maybe`, or `true` without a token |
| `oversized` | `--bytes N` (default 16 MiB) | a well-formed listing padded to N bytes, with `Content-Length`; add `chunked` to omit it |
| `truncate-body` | | declares the full length, sends half, closes |
| `chunked` (modifier) | `--chunk N` | the same body with `Transfer-Encoding: chunked` |
| `no-echo` (modifier) | | keys stay encoded but `<EncodingType>` is left out |
| `bad-encoding` (modifier) | | adds keys with broken escapes (`bad%ZZ.bin`, `trunc%E`) to an encoded page |
| `raw-bytes` (modifier) | | writes the raw `0xFF`, `0xE9` and `0x01` keys into the XML unencoded (not well-formed) |
| `page-cap` (modifier) | `--max N` | answers at most N keys per page whatever `max-keys` asks |

Examples:

```sh
python3 -I s3_fixture.py ctl add status --code 503 --retry-after 1 --count 3   # three throttles, then normal
python3 -I s3_fixture.py ctl add hold-headers --prefix big/                    # hold big/ listings until `ctl release`
python3 -I s3_fixture.py ctl add hold-body --seconds 20 --count 1
python3 -I s3_fixture.py ctl add malformed --variant truncated --count 1
python3 -I s3_fixture.py ctl rename meta/a.csv meta/a-renamed.csv
```

## Request log

Every request writes an arrival record and a later `{"seq": N, "done": …}`
record to the JSON-lines log: sequence number, UTC time, operation, bucket,
prefix, delimiter, `max-keys`, whether a continuation token or `start-after`
was sent, `encoding-type`, `signed`, `token`, the rules applied, the keys,
common prefixes and truncation it answered, then status, bytes, milliseconds
and outcome (`ok`, `held-released`, `held-elapsed`, `client-closed`). Object
requests additionally record the key and only the presence of Range, If-Match
and If-Unmodified-Since, never any header value. Stall
connections are recorded as `stall-connect` with the bytes received and how
they ended. `ctl mark` before a step and `ctl stats --since` after it give the
LIST count of that step. The file keeps appending across runs, and each run
starts with a `serve on …` mark and sequence number 1; the in-memory log that
`ctl log` reads holds the current run's last 200,000 records.

The control port answers only `127.0.0.1`, and `ctl` explicitly bypasses
ambient environment/system proxies for this fixed loopback address. It refuses a POST that does not
send `Content-Type: application/json` (415) or that names an `Origin` (403),
so a web page cannot change rules through a cross-site request, and answers
400 with a reason to a non-integer `since` or `limit`.

## Verification

`python3 -I -B test_object_reads.py` runs eight standard-library unit checks
against one owned `127.0.0.1:0` HTTP server. It never invokes `serve`, control,
stall or the existing acceptance ports, and joins all test handlers/server
threads before deleting its scratch log. It covers the pinned source and
mismatch refusal, LIST/HEAD/GET witness agreement, exact range bytes and HEAD
range semantics, 416, precondition precedence, immutable/bodyless control
objects, path separation, absence of secret header values in logs and a
control call succeeding despite a controlled unusable loopback proxy. This is
fixture behavior evidence; application/native Open remains separate.


`python3 -I -B test_verifier_ownership.py` checks startup refusals, child
reaping and the ownership prerequisites for HTTP requests.

`python3 -I verify.py [--out FILE]` starts its own fixture on ports
19184–19186 and checks the listing/control/failure behaviors with a plain HTTP client: loopback
binding of all three ports, ListBuckets, HeadBucket, the encoding echo,
5,000-key paging in byte order, the 500-key page, `start-after`, directories,
the exact bytes of every special name after the Driver's form-style decoding,
the legacy XML listing, the request log (no header value reaches it), object
edits, the `wp3` delay, both holds with timing, three 503s then 200, each
`Retry-After` form, 403 and 401, all malformed variants, oversized with and
without `Content-Length`, a chunked page identical to the plain one, the
missing echo, broken escapes, raw bytes, a truncated body, `page-cap`, outage
and restore, the TLS-handshake stall, rule precedence (replacement, the
newest rule winning, a shadowed rule keeping its count), the control API's
400/415/403 answers, the `ctl` command line and shutdown. It always stops its
fixture and removes its scratch directory, even when a check fails.

The [recorded pre-oracle run](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-s3-fixture/results/20261101-verify-macos-arm64.json)
passed 31 checks on macOS 27.0.1 arm64 with Python 3.12.10. The verifier
reported cleanup of its process, S3 listener and scratch directory. Those
results qualify the fixture's protocol behavior to a standard client.

On 2026-11-23 the restored fixture passed eight object-read tests, five
verifier ownership tests and all 31 protocol checks on macOS 27.0.1 arm64
with Python 3.12.10. The verifier used ports 19384–19386 and closed all
three listeners. A second verifier targeting the same ports as an owned
sibling fixture refused that responder and preserved the sibling's state.
The tracked Parquet oracle is 346,300 bytes with SHA-256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
[#1233](https://github.com/prisena/prisena/issues/1233)

Run the Host backend test from the repository root with an owned fixture
running on the default port.

```sh
PRISENA_S3_FIXTURE_URL=http://127.0.0.1:19084 cargo test --locked \
  -p prisena-storage-access --features s3 \
  s3::tests::restored_fixture_serves_listing_and_the_exact_guarded_parquet_bytes \
  -- --ignored --exact
```

The test uses synthetic credentials and compares the first and last 4 KiB
of the oracle with the tracked file. Its request log should show three
signed LISTs, two HEADs and two conditional GETs.
[#1234](https://github.com/prisena/prisena/issues/1234)

## Limits

This is not S3: no SigV4 verification, only the fixed oracle has an object
body, path style only, ListObjectsV2 only and no TLS on the S3 port.
Rules are global to the endpoint, not per Connection. Responses always close
the connection, so every request opens a new one.
