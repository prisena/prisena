#!/usr/bin/env python3
"""Programmable S3-compatible loopback endpoint for Storage Browser owner smokes.

Standard library only. `serve` answers path-style ListObjectsV2, HeadBucket,
GetBucketLocation, ListBuckets and one fixed Parquet read oracle on 127.0.0.1,
holds connections unanswered
on a stall port, and serves a JSON control API on a third 127.0.0.1 port;
`ctl` drives that API while the endpoint runs (rules, held responses,
outage, object edits, request log). See
README.md. It never checks a signature and never records a header value:
the request log keeps only whether a request was signed.
"""

import argparse
import base64
import bisect
import datetime
import email.utils
import hashlib
import json
import os
import pathlib
import re
import signal
import socket
import sys
import threading
import time
import unicodedata
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from xml.sax.saxutils import escape

HOST = "127.0.0.1"
HERE = pathlib.Path(__file__).resolve().parent
NS = "http://s3.amazonaws.com/doc/2006-03-01/"
BASE_TIME = datetime.datetime(2026, 10, 31, 12, 0, 0, tzinfo=datetime.timezone.utc)
ORACLE_KEY = b"oracle/prisena-demo.parquet"
ORACLE_SIZE = 346_300
ORACLE_SHA256 = "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588"
ORACLE_SOURCE = HERE.parent.parent / "test-data" / "prisena-demo.parquet"
HOLD_CAP_SECONDS = 900
LOG_MEMORY = 200_000
ERROR_CODES = {
    400: "BadRequest",
    401: "Unauthorized",
    403: "AccessDenied",
    404: "NoSuchKey",
    412: "PreconditionFailed",
    416: "InvalidRange",
    429: "TooManyRequests",
    500: "InternalError",
    503: "SlowDown",
}
RESPONSE_KINDS = {"hold-headers", "hold-body", "status", "malformed", "oversized", "truncate-body"}
MODIFIER_KINDS = {"no-echo", "bad-encoding", "raw-bytes", "chunked", "page-cap"}
RULE_OPERATIONS = ("list", "head", "get-object", "head-object", "any")
MALFORMED = {"truncated", "wrong-root", "doctype", "bad-truncated", "token-mismatch"}


def log_line(message):
    print(f"[s3-fixture] {message}", file=sys.stderr, flush=True)


def now_iso():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="milliseconds")


class Obj:
    __slots__ = ("size", "etag", "modified", "body")

    def __init__(self, key, size, modified, version=0, *, body=None):
        self.body = body
        self.size = len(body) if body is not None else size
        self.etag = (hashlib.sha256(body).hexdigest() if body is not None else
                     hashlib.md5(key + str(size).encode() + str(version).encode()).hexdigest())
        self.modified = modified


def parquet_oracle():
    """Load only this tracked, bounded source before any listener is started."""
    with ORACLE_SOURCE.open("rb") as source:
        body = source.read(ORACLE_SIZE + 1)
    if len(body) != ORACLE_SIZE or hashlib.sha256(body).hexdigest() != ORACLE_SHA256:
        raise ValueError("tracked Parquet oracle size/SHA256 mismatch")
    return Obj(ORACLE_KEY, ORACLE_SIZE, BASE_TIME, body=body)


def single_range(value, size):
    """One inclusive bytes range; reject malformed/multiple/unsatisfiable input."""
    match = re.fullmatch(r"bytes=([0-9]*)-([0-9]*)", value.strip())
    if not match or not any(match.groups()):
        raise ValueError("invalid range")
    first, last = match.groups()
    if not first:
        suffix = int(last)
        if suffix == 0 or size == 0:
            raise ValueError("unsatisfiable range")
        return max(0, size - suffix), size - 1
    start = int(first)
    end = int(last) if last else size - 1
    if start >= size or end < start:
        raise ValueError("unsatisfiable range")
    return start, min(end, size - 1)


def object_precondition_failed(headers, item):
    """S3 If-Match takes precedence over If-Unmodified-Since; no header logging."""
    etags = headers.get_all("If-Match")
    if etags is not None:
        expected = '"' + item.etag + '"'
        return not any(tag.strip() in ("*", expected)
                       for value in etags for tag in value.split(","))
    value = headers.get("If-Unmodified-Since")
    if value is None:
        return False
    try:
        timestamp = email.utils.parsedate_to_datetime(value)
        if timestamp.tzinfo is None:
            timestamp = timestamp.replace(tzinfo=datetime.timezone.utc)
    except (TypeError, ValueError, OverflowError):
        # HTTP ignores an invalid date; it is not proof of a matching witness.
        return False
    return item.modified > timestamp


def dataset():
    """The fixed objects of both buckets, as {bucket: {key bytes: Obj}}."""
    owner = {}
    offset = 0

    def put(key, size):
        nonlocal offset
        offset += 1
        raw = key if isinstance(key, bytes) else key.encode()
        owner[raw] = Obj(raw, size, BASE_TIME + datetime.timedelta(seconds=offset))

    put("README.txt", 512)
    for i in range(5000):
        put(f"big/part-{i:05d}.parquet", 1000 + i)
    for d in range(8):
        for i in range(120):
            put(f"dirs/d{d}/file-{i:03d}.csv", 100 + i)
    for i in range(500):
        put(f"page500/item-{i:03d}.json", 64)
    for name in ("a.csv", "b.csv", "c.csv"):
        put(f"meta/{name}", 10)
    for name in (
        "with space.txt",
        "plus+sign.txt",
        "percent%41.txt",
        "question?.txt",
        "hash#.txt",
        "amp&.txt",
        "lt<gt>.txt",
        'quote".txt',
        "apos'.txt",
        "tab\tname.txt",
        "中文名.parquet",
        "emoji-\U0001f642.txt",
        unicodedata.normalize("NFC", "café-nfc.txt"),
        unicodedata.normalize("NFD", "café-nfd.txt"),
        "long-" + "a" * 246 + ".txt",
        "longer-" + "b" * 700,
        "c" * (1024 - len("names/")),
        "d" * (1025 - len("names/")),
    ):
        put("names/" + name, 1)
    put(b"names/raw-\xff.bin", 1)
    put(b"names/latin1-caf\xe9.parquet", 1)
    put(b"names/ctl-\x01.bin", 1)
    owner[ORACLE_KEY] = parquet_oracle()
    wp3 = {b"slow/late.parquet": Obj(b"slow/late.parquet", 1, BASE_TIME)}
    return {"owner": owner, "wp3": wp3}


def xml_text(key):
    """XML text for a raw key, or None when XML 1.0 cannot carry it."""
    try:
        text = key.decode("utf-8")
    except UnicodeDecodeError:
        return None
    for char in text:
        if char in "\t\n\r":
            continue
        code = ord(char)
        if code < 0x20 or 0xD800 <= code <= 0xDFFF or code in (0xFFFE, 0xFFFF):
            return None
    return escape(text)


def url_text(value):
    # The form encoding the S3 SDKs decode: '+' is a space, '%2B' a plus.
    return urllib.parse.quote_plus(value, safe="/")


def successor(prefix):
    data = bytearray(prefix)
    while data:
        if data[-1] < 0xFF:
            data[-1] += 1
            return bytes(data)
        data.pop()
    return None


def http_date(offset_seconds):
    return email.utils.formatdate(time.time() + offset_seconds, usegmt=True)


class Rule:
    def __init__(self, rule_id, spec):
        kind = spec.get("kind")
        if kind not in RESPONSE_KINDS | MODIFIER_KINDS:
            raise ValueError(f"unknown kind {kind!r}")
        if kind == "status" and not isinstance(spec.get("code"), int):
            raise ValueError("status needs an integer code")
        if kind == "malformed" and spec.get("variant", "truncated") not in MALFORMED:
            raise ValueError(f"malformed variant must be one of {sorted(MALFORMED)}")
        if kind == "page-cap" and not (isinstance(spec.get("max"), int) and spec["max"] > 0):
            raise ValueError("page-cap needs a positive max")
        if spec.get("op", "list") not in RULE_OPERATIONS:
            raise ValueError("op must be list, head, get-object, head-object or any")
        count = spec.get("count")
        if count is not None and (not isinstance(count, int) or count < 1):
            raise ValueError("count must be a positive integer")
        self.id = rule_id
        self.spec = dict(spec)
        self.remaining = count

    def matches(self, op, bucket, prefix):
        spec = self.spec
        if spec.get("op", "list") not in ("any", op):
            return False
        if spec.get("bucket") and spec["bucket"] != bucket:
            return False
        wanted = spec.get("prefix")
        return not wanted or prefix.startswith(wanted.encode())

    def describe(self):
        return {**self.spec, "id": self.id, "remaining": self.remaining}

    @property
    def family(self):
        """Rules of one family compete: every response kind is one family,
        each modifier is its own."""
        kind = self.spec["kind"]
        return "response" if kind in RESPONSE_KINDS else kind

    @property
    def scope(self):
        return (self.spec.get("op", "list"), self.spec.get("bucket"), self.spec.get("prefix"))

    def overlaps(self, other):
        (op, bucket, prefix), (other_op, other_bucket, other_prefix) = self.scope, other.scope
        if op != other_op and "any" not in (op, other_op):
            return False
        if bucket and other_bucket and bucket != other_bucket:
            return False
        return not prefix or not other_prefix or prefix.startswith(other_prefix) or other_prefix.startswith(prefix)


class State:
    def __init__(self, log_path, wp3_delay, *, allow_oracle_rewrite=False):
        self.lock = threading.Condition()
        self.buckets = dataset()
        self.allow_oracle_rewrite = allow_oracle_rewrite
        self.oracle_rewritten = False
        self.sorted = {name: sorted(objects) for name, objects in self.buckets.items()}
        self.rules = []
        self.next_rule = 1
        self.seq = 0
        self.entries = []
        self.release_generation = 0
        self.waiting = 0
        self.wp3_delay = wp3_delay
        self.log_path = log_path
        log_path.parent.mkdir(parents=True, exist_ok=True)
        self.log_file = open(log_path, "a", encoding="utf-8")
        self.versions = {}
        self.closed = False

    # -- request log ---------------------------------------------------
    def record(self, entry):
        with self.lock:
            self.seq += 1
            entry = {"seq": self.seq, "time": now_iso(), **entry}
            self.entries.append(entry)
            if len(self.entries) > LOG_MEMORY:
                del self.entries[: len(self.entries) - LOG_MEMORY]
            if not self.closed:
                self.log_file.write(json.dumps(entry, ensure_ascii=True) + "\n")
                self.log_file.flush()
            return entry

    def finish(self, entry, **fields):
        with self.lock:
            entry.update(fields)
            if not self.closed:
                self.log_file.write(json.dumps({"seq": entry["seq"], "done": fields}) + "\n")
                self.log_file.flush()

    def close(self):
        """Stops log writes first, so a handler released at shutdown cannot
        write to a closed file."""
        with self.lock:
            self.closed = True
            self.log_file.close()

    # -- rules ---------------------------------------------------------
    def add_rule(self, spec):
        """The newest rule wins: a rule of the same family and the same
        scope (op, bucket, prefix) is replaced, and an older overlapping one
        of the same family stays but is shadowed where both match."""
        with self.lock:
            rule = Rule(self.next_rule, spec)
            self.next_rule += 1
            replaced = [r.id for r in self.rules if r.family == rule.family and r.scope == rule.scope]
            self.rules = [r for r in self.rules if r.id not in replaced]
            shadows = [r.id for r in self.rules if r.family == rule.family and r.overlaps(rule)]
            self.rules.append(rule)
            return {**rule.describe(), "replaced": replaced, "shadows": shadows}

    def clear_rules(self):
        with self.lock:
            removed = len(self.rules)
            self.rules.clear()
            return removed

    def plan(self, op, bucket, prefix):
        """Applies, newest first, one matching rule per family (one response
        kind and each modifier). Only an applied rule spends its count; a
        shadowed rule is left as it was."""
        plan = {}
        names = []
        with self.lock:
            for rule in reversed(list(self.rules)):
                if not rule.matches(op, bucket, prefix):
                    continue
                family = rule.family
                if family in plan:
                    continue
                plan[family] = rule.spec
                names.append(f"{rule.spec['kind']}#{rule.id}")
                if rule.remaining is not None:
                    rule.remaining -= 1
                    if rule.remaining == 0:
                        self.rules.remove(rule)
        return plan, names

    # -- held responses ------------------------------------------------
    def hold(self, seconds):
        deadline = time.monotonic() + (seconds if seconds is not None else HOLD_CAP_SECONDS)
        with self.lock:
            generation = self.release_generation
            self.waiting += 1
            try:
                while True:
                    if self.release_generation != generation:
                        return "released"
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        return "elapsed" if seconds is not None else "cap"
                    self.lock.wait(remaining)
            finally:
                self.waiting -= 1

    def release(self):
        with self.lock:
            waiting = self.waiting
            self.release_generation += 1
            self.lock.notify_all()
            return waiting

    # -- objects -------------------------------------------------------
    def rewrite_oracle(self):
        """Replace the in-memory test object with a different fixed revision."""
        with self.lock:
            if not self.allow_oracle_rewrite:
                raise ValueError("the built-in Parquet oracle is immutable")
            if self.oracle_rewritten:
                raise ValueError("the test oracle is already rewritten")
            objects = self.buckets["owner"]
            original = objects[ORACLE_KEY]
            body = original.body
            assert body is not None
            replacement = body[:4] + bytes([body[4] ^ 1]) + body[5:]
            modified = original.modified + datetime.timedelta(seconds=1)
            objects[ORACLE_KEY] = Obj(ORACLE_KEY, original.size, modified, body=replacement)
            self.oracle_rewritten = True
            return {"rewritten": True, "size": original.size}

    def edit(self, request):
        op = request.get("op")
        bucket = request.get("bucket", "owner")
        key = request.get("key", "").encode()
        with self.lock:
            objects = self.buckets.get(bucket)
            if objects is None:
                raise ValueError(f"unknown bucket {bucket!r}")
            if not key or len(key) > 1024:
                raise ValueError("key must be 1-1024 bytes")
            target = request.get("to", "").encode() if op == "rename" else None
            if bucket == "owner" and (key == ORACLE_KEY or target == ORACLE_KEY):
                raise ValueError("the built-in Parquet oracle is immutable")
            if op == "put":
                version = self.versions.get((bucket, key), 0) + 1
                self.versions[(bucket, key)] = version
                size = int(request.get("size", 1))
                objects[key] = Obj(key, size, datetime.datetime.now(datetime.timezone.utc), version)
            elif op == "delete":
                if objects.pop(key, None) is None:
                    raise ValueError("no such key")
            elif op == "rename":
                target = request.get("to", "").encode()
                if key not in objects or not target or len(target) > 1024:
                    raise ValueError("rename needs an existing key and a 1-1024 byte target")
                objects[target] = objects.pop(key)
                objects[target].modified = datetime.datetime.now(datetime.timezone.utc)
            else:
                raise ValueError("op must be put, delete or rename")
            self.sorted[bucket] = sorted(objects)
            return {"bucket": bucket, "objects": len(objects)}

    def listing(self, bucket, prefix, delimiter, max_keys, start):
        with self.lock:
            keys = self.sorted[bucket]
            objects = self.buckets[bucket]
            i = max(bisect.bisect_left(keys, prefix), start(keys))
            contents, prefixes, next_key = [], [], None
            while i < len(keys):
                key = keys[i]
                if not key.startswith(prefix):
                    break
                if len(contents) + len(prefixes) == max_keys:
                    next_key = key
                    break
                rest = key[len(prefix):]
                cut = rest.find(delimiter) if delimiter else -1
                if cut >= 0:
                    common = prefix + rest[: cut + len(delimiter)]
                    prefixes.append(common)
                    after = successor(common)
                    i = bisect.bisect_left(keys, after) if after else len(keys)
                    continue
                item = objects[key]
                contents.append((key, item.size, item.etag, item.modified))
                i += 1
            return contents, prefixes, next_key

    def stats(self, since):
        with self.lock:
            entries = [e for e in self.entries if e["seq"] > since and "op" in e]
        result = {"since": since, "requests": 0, "lists": 0, "signed": 0, "stallConnections": 0,
                  "byStatus": {}, "listsByPrefix": {}, "rules": {}}
        for entry in entries:
            if entry["op"] == "stall-connect":
                result["stallConnections"] += 1
                continue
            result["requests"] += 1
            status = str(entry.get("status"))
            result["byStatus"][status] = result["byStatus"].get(status, 0) + 1
            result["signed"] += bool(entry.get("signed"))
            if entry["op"] == "list":
                result["lists"] += 1
                label = f"{entry.get('bucket')}/{entry.get('prefix', '')}"
                result["listsByPrefix"][label] = result["listsByPrefix"].get(label, 0) + 1
            for name in entry.get("rules", []):
                kind = name.split("#")[0]
                result["rules"][kind] = result["rules"].get(kind, 0) + 1
        return result


def parse_query(query):
    params = {}
    for part in query.split("&") if query else []:
        name, _, value = part.partition("=")
        params[urllib.parse.unquote(name)] = urllib.parse.unquote_to_bytes(value.replace("+", " "))
    return params


def is_signed(handler, params):
    return "authorization" in {k.lower() for k in handler.headers.keys()} or "X-Amz-Signature" in params


class S3Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "prisena-s3-fixture"
    sys_version = ""

    def log_message(self, format, *args):  # noqa: A002 - the base signature
        pass

    @property
    def state(self):
        return self.server.state

    def do_HEAD(self):
        self.handle_request(head=True)

    def do_GET(self):
        self.handle_request(head=False)

    def handle_request(self, head):
        self.close_connection = True
        started = time.monotonic()
        path, _, query = self.path.partition("?")
        params = parse_query(query)
        segments = [s for s in path.split("/") if s]
        bucket = urllib.parse.unquote(segments[0]) if segments else ""
        object_path = len(segments) > 1
        # Preserve all key separators and decode percent escapes once. A key
        # is never a filesystem path, and '+' in the URL path stays literal.
        object_key = urllib.parse.unquote_to_bytes(path.removeprefix("/").partition("/")[2])
        if head:
            op = "head" if bucket and not object_path else "head-object"
        elif not bucket:
            op = "list-buckets"
        elif object_path:
            op = "get-object"
        elif "location" in params:
            op = "location"
        else:
            op = "list"
        prefix = params.get("prefix", b"")
        entry = self.state.record({
            "op": op,
            "method": "HEAD" if head else "GET",
            "bucket": bucket,
            "prefix": prefix.decode("utf-8", "backslashreplace"),
            "delimiter": params.get("delimiter", b"").decode("utf-8", "backslashreplace"),
            "maxKeys": params.get("max-keys", b"").decode("ascii", "replace") or None,
            "continuation": "continuation-token" in params,
            "startAfter": "start-after" in params,
            "encodingType": params.get("encoding-type", b"").decode("ascii", "replace") or None,
            "signed": is_signed(self, params),
            "token": any(k.lower() == "x-amz-security-token" for k in self.headers.keys()),
            **({"objectKey": object_key.decode("utf-8", "backslashreplace"),
                "range": "Range" in self.headers, "ifMatch": "If-Match" in self.headers,
                "ifUnmodifiedSince": "If-Unmodified-Since" in self.headers} if object_path else {}),
        })
        self.seq = entry["seq"]
        plan, rules = self.state.plan(op, bucket, prefix)
        if rules:
            entry["rules"] = rules
        log_line(f"#{entry['seq']} {entry['method']} {op} {bucket or '-'} prefix={entry['prefix']!r}"
                 f"{' signed' if entry['signed'] else ''}{' rules=' + ','.join(rules) if rules else ''}")
        outcome = "ok"
        status = 0
        sent = 0
        try:
            response = plan.get("response", {})
            kind = response.get("kind")
            if bucket == "wp3" and op == "list" and prefix.startswith(b"slow/"):
                log_line(f"#{entry['seq']} slow listing dispatched; answering in {self.state.wp3_delay:g} s")
                self.state.hold(self.state.wp3_delay)
            if kind == "hold-headers":
                seconds = response.get("seconds")
                log_line(f"#{entry['seq']} holding headers "
                         + (f"for {seconds:g} s" if seconds is not None else "until `ctl release`"))
                outcome = "held-" + self.state.hold(seconds)
            if kind == "status":
                status, sent = self.send_error_xml(response, bucket, head)
            elif op == "list-buckets":
                status, sent = self.send_body(200, self.list_buckets(), plan, head)
            elif op in ("head", "location"):
                if bucket not in self.state.buckets:
                    status, sent = self.send_error_xml({"code": 404, "s3code": "NoSuchBucket"}, bucket, head)
                elif op == "head":
                    status, sent = self.send_body(200, b"", plan, True,
                                                  extra={"x-amz-bucket-region": "us-east-1"})
                else:
                    body = (f'<?xml version="1.0" encoding="UTF-8"?>\n'
                            f'<LocationConstraint xmlns="{NS}"></LocationConstraint>').encode()
                    status, sent = self.send_body(200, body, plan, head)
            elif op in ("get-object", "head-object"):
                status, sent = self.object_response(bucket, object_key, params, head)
            else:
                status, sent, outcome = self.list_objects(bucket, params, plan, entry, outcome)
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError, socket.timeout):
            outcome = "client-closed"
        except Exception as error:  # a fixture bug must not kill the server
            outcome = f"error: {error.__class__.__name__}: {error}"
        elapsed = int((time.monotonic() - started) * 1000)
        self.state.finish(entry, status=status, bytes=sent, ms=elapsed, outcome=outcome)
        log_line(f"#{entry['seq']} -> {status or '-'} {sent} B {elapsed} ms {outcome}")

    def object_response(self, bucket, key, params, head):
        with self.state.lock:
            item = self.state.buckets.get(bucket, {}).get(key)
        if bucket != "owner" or key != ORACLE_KEY or item is None or item.body is None:
            return self.send_error_xml({"code": 404}, bucket, head)
        if "versionId" in params or "partNumber" in params:
            return self.send_error_xml({"code": 400, "s3code": "InvalidArgument",
                                       "message": "the oracle is unversioned and not multipart"}, bucket, head)
        if object_precondition_failed(self.headers, item):
            return self.send_error_xml({"code": 412}, bucket, head)
        ranges = self.headers.get_all("Range")
        start, end = 0, item.size - 1
        if ranges is not None:
            try:
                if len(ranges) != 1:
                    raise ValueError("multiple range fields")
                start, end = single_range(ranges[0], item.size)
            except ValueError:
                return self.send_error_xml({"code": 416}, bucket, head,
                                           extra={"Content-Range": f"bytes */{item.size}",
                                                  "Accept-Ranges": "bytes"})
        # HeadObject with a satisfiable Range changes Content-Length only.
        # GetObject returns the selected bytes with 206 and Content-Range.
        status = 206 if ranges is not None and not head else 200
        self.send_response(status)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(end - start + 1))
        self.send_header("ETag", '"' + item.etag + '"')
        self.send_header("Last-Modified", email.utils.format_datetime(item.modified, usegmt=True))
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("x-amz-request-id", f"fixture-{self.seq}")
        self.send_header("Connection", "close")
        if status == 206:
            self.send_header("Content-Range", f"bytes {start}-{end}/{item.size}")
        self.end_headers()
        if not head:
            self.wfile.write(memoryview(item.body)[start:end + 1])
        self.wfile.flush()
        return status, 0 if head else end - start + 1

    def list_buckets(self):
        buckets = "".join(
            f"<Bucket><Name>{name}</Name><CreationDate>2026-10-31T12:00:00.000Z</CreationDate></Bucket>"
            for name in sorted(self.state.buckets))
        return (f'<?xml version="1.0" encoding="UTF-8"?>\n<ListAllMyBucketsResult xmlns="{NS}">'
                f"<Owner><ID>prisena-fixture</ID></Owner><Buckets>{buckets}</Buckets>"
                f"</ListAllMyBucketsResult>").encode()

    def list_objects(self, bucket, params, plan, entry, outcome):
        if bucket not in self.state.buckets:
            return (*self.send_error_xml({"code": 404, "s3code": "NoSuchBucket"}, bucket, False), outcome)
        if params.get("list-type") != b"2":
            return (*self.send_error_xml({"code": 400, "s3code": "InvalidArgument",
                                          "message": "only ListObjectsV2 (list-type=2)"}, bucket, False), outcome)
        encoding = params.get("encoding-type")
        if encoding not in (None, b"url"):
            return (*self.send_error_xml({"code": 400, "s3code": "InvalidArgument",
                                          "message": "Invalid Encoding Method specified in Request"},
                                         bucket, False), outcome)
        encoded = encoding == b"url"
        prefix = params.get("prefix", b"")
        delimiter = params.get("delimiter", b"")
        try:
            max_keys = max(0, min(1000, int(params.get("max-keys", b"1000"))))
        except ValueError:
            return (*self.send_error_xml({"code": 400, "s3code": "InvalidArgument",
                                          "message": "max-keys"}, bucket, False), outcome)
        if "page-cap" in plan:
            max_keys = min(max_keys, plan["page-cap"]["max"])
        token = params.get("continuation-token")
        start_after = params.get("start-after")
        if token is not None:
            try:
                text = token.decode("ascii")
                if not text.startswith("v1."):
                    raise ValueError
                resume = base64.urlsafe_b64decode(text[3:] + "=" * (-len(text[3:]) % 4))
            except (ValueError, UnicodeDecodeError):
                return (*self.send_error_xml({"code": 400, "s3code": "InvalidArgument",
                                              "message": "The continuation token provided is incorrect"},
                                             bucket, False), outcome)
            start = lambda keys: bisect.bisect_left(keys, resume)  # noqa: E731
        elif start_after:
            start = lambda keys: bisect.bisect_right(keys, start_after)  # noqa: E731
        else:
            start = lambda keys: 0  # noqa: E731
        contents, prefixes, next_key = self.state.listing(bucket, prefix, delimiter, max_keys, start)
        raw = "raw-bytes" in plan

        def text(value):
            if raw and xml_text(value) is None:
                return value
            if encoded:
                return url_text(value).encode()
            plain = xml_text(value)
            return None if plain is None else plain.encode()

        response = plan.get("response", {})
        variant = response.get("variant", "truncated") if response.get("kind") == "malformed" else None
        parts = [b'<?xml version="1.0" encoding="UTF-8"?>\n']
        if variant == "doctype":
            parts.append(b"<!DOCTYPE ListBucketResult [<!ENTITY x 'boom'>]>\n")
        if variant == "wrong-root":
            parts = [b'<?xml version="1.0" encoding="UTF-8"?>\n<Other/>']
        else:
            parts.append(f'<ListBucketResult xmlns="{NS}"><Name>{bucket}</Name>'.encode())
            parts.append(b"<Prefix>" + (text(prefix) or b"") + b"</Prefix>")
            if delimiter:
                parts.append(b"<Delimiter>" + (text(delimiter) or b"") + b"</Delimiter>")
            if start_after:
                parts.append(b"<StartAfter>" + (text(start_after) or b"") + b"</StartAfter>")
            if token is not None:
                parts.append(b"<ContinuationToken>" + escape(token.decode("ascii")).encode()
                             + b"</ContinuationToken>")
            items = []
            skipped = 0
            for key, size, etag, modified in contents:
                body = text(key)
                if body is None:
                    skipped += 1
                    continue
                items.append(
                    b"<Contents><Key>" + body + b"</Key><LastModified>"
                    + modified.strftime("%Y-%m-%dT%H:%M:%S.").encode()
                    + f"{modified.microsecond // 1000:03d}Z".encode()
                    + b"</LastModified><ETag>&quot;" + etag.encode() + b"&quot;</ETag><Size>"
                    + str(size).encode() + b"</Size><StorageClass>STANDARD</StorageClass></Contents>")
            if "bad-encoding" in plan and encoded:
                visible = url_text(prefix).encode()
                for suffix in (b"bad%ZZ.bin", b"trunc%E"):
                    items.append(b"<Contents><Key>" + visible + suffix + b"</Key><LastModified>"
                                 b"2026-10-31T12:00:00.000Z</LastModified><ETag>&quot;0&quot;</ETag>"
                                 b"<Size>1</Size><StorageClass>STANDARD</StorageClass></Contents>")
            for common in prefixes:
                body = text(common)
                if body is None:
                    skipped += 1
                    continue
                items.append(b"<CommonPrefixes><Prefix>" + body + b"</Prefix></CommonPrefixes>")
            if skipped:
                entry["skippedUnrepresentable"] = skipped
            parts.append(f"<KeyCount>{len(contents) + len(prefixes)}</KeyCount>"
                         f"<MaxKeys>{max_keys}</MaxKeys>".encode())
            if encoded and "no-echo" not in plan:
                parts.append(b"<EncodingType>url</EncodingType>")
            truncated = next_key is not None
            if variant == "bad-truncated":
                parts.append(b"<IsTruncated>maybe</IsTruncated>")
            elif variant == "token-mismatch":
                parts.append(b"<IsTruncated>true</IsTruncated>")
            else:
                parts.append(b"<IsTruncated>" + (b"true" if truncated else b"false") + b"</IsTruncated>")
                if truncated:
                    token_text = "v1." + base64.urlsafe_b64encode(next_key).decode().rstrip("=")
                    parts.append(b"<NextContinuationToken>" + token_text.encode() + b"</NextContinuationToken>")
            parts.extend(items)
            parts.append(b"</ListBucketResult>")
        body = b"".join(parts)
        if variant == "truncated":
            body = body[: max(len(body) // 2, 1)]
        entry["keys"] = len(contents)
        entry["commonPrefixes"] = len(prefixes)
        entry["truncated"] = next_key is not None
        kind = response.get("kind")
        if kind == "oversized":
            status, sent = self.send_oversized(response, plan)
        elif kind == "hold-body":
            status, sent, held = self.send_held_body(body, response, plan)
            outcome = "held-" + held
        elif kind == "truncate-body":
            status, sent = self.send_truncated(body)
        else:
            status, sent = self.send_body(200, body, plan, False)
        return status, sent, outcome

    # -- senders -------------------------------------------------------
    def start_response(self, status, length, plan, extra=None):
        self.send_response(status)
        self.send_header("Content-Type", "application/xml")
        self.send_header("x-amz-request-id", f"fixture-{self.seq}")
        self.send_header("Connection", "close")
        for name, value in (extra or {}).items():
            self.send_header(name, value)
        chunked = "chunked" in plan and (length is None or length > 0)
        if chunked:
            self.send_header("Transfer-Encoding", "chunked")
        else:
            self.send_header("Content-Length", str(length or 0))
        self.end_headers()
        return chunked

    def write(self, data, chunked):
        if not data:
            return 0
        if chunked:
            self.wfile.write(f"{len(data):x}\r\n".encode() + data + b"\r\n")
        else:
            self.wfile.write(data)
        return len(data)

    def finish_chunked(self, chunked):
        if chunked:
            self.wfile.write(b"0\r\n\r\n")
        self.wfile.flush()

    def send_body(self, status, body, plan, head, extra=None):
        chunked = self.start_response(status, len(body), plan, extra)
        sent = 0
        if not head:
            size = int(plan.get("chunked", {}).get("chunk", 4096)) if chunked else len(body) or 1
            for offset in range(0, len(body), size):
                sent += self.write(body[offset: offset + size], chunked)
            self.finish_chunked(chunked)
        return status, sent

    def send_error_xml(self, spec, bucket, head, extra=None):
        code = spec["code"]
        s3code = spec.get("s3code") or ERROR_CODES.get(code, "FixtureError")
        message = spec.get("message", f"fixture rule returned {code}")
        body = (f'<?xml version="1.0" encoding="UTF-8"?>\n<Error><Code>{s3code}</Code>'
                f"<Message>{escape(message)}</Message><Resource>/{escape(bucket)}</Resource>"
                f"<RequestId>fixture-{self.seq}</RequestId></Error>").encode()
        extra = dict(extra or {})
        retry_after = spec.get("retryAfter")
        if retry_after is not None:
            if retry_after.isdigit():
                extra["Retry-After"] = retry_after
            elif retry_after.startswith("date") and retry_after[4:5] in "+-" and retry_after[5:].isdigit():
                offset = int(retry_after[5:]) * (1 if retry_after[4] == "+" else -1)
                extra["Retry-After"] = http_date(offset)
            else:
                extra["Retry-After"] = retry_after
        self.send_response(code)
        self.send_header("Content-Type", "application/xml")
        self.send_header("x-amz-request-id", f"fixture-{self.seq}")
        self.send_header("Connection", "close")
        for name, value in extra.items():
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if not head:
            self.wfile.write(body)
        self.wfile.flush()
        return code, 0 if head else len(body)

    def send_oversized(self, response, plan):
        total = int(response.get("bytes", 16 * 1024 * 1024))
        head = (f'<?xml version="1.0" encoding="UTF-8"?>\n<ListBucketResult xmlns="{NS}">'
                "<EncodingType>url</EncodingType><IsTruncated>false</IsTruncated>").encode()
        tail = b"</ListBucketResult>"
        padding = max(total - len(head) - len(tail), 0)
        chunked = self.start_response(200, None if "chunked" in plan else len(head) + padding + len(tail), plan)
        size = int(plan.get("chunked", {}).get("chunk", 65536)) if chunked else 65536
        sent = self.write(head, chunked)
        block = b" " * size
        while padding > 0:
            piece = block[: min(size, padding)]
            sent += self.write(piece, chunked)
            padding -= len(piece)
        sent += self.write(tail, chunked)
        self.finish_chunked(chunked)
        return 200, sent

    def send_held_body(self, body, response, plan):
        chunked = self.start_response(200, len(body), plan)
        half = len(body) // 2
        sent = self.write(body[:half], chunked)
        self.wfile.flush()
        seconds = response.get("seconds")
        log_line(f"#{self.seq} headers sent, holding the body "
                 + (f"for {seconds:g} s" if seconds is not None else "until `ctl release`"))
        held = self.state.hold(seconds)
        sent += self.write(body[half:], chunked)
        self.finish_chunked(chunked)
        return 200, sent, held

    def send_truncated(self, body):
        self.send_response(200)
        self.send_header("Content-Type", "application/xml")
        self.send_header("Connection", "close")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        half = body[: len(body) // 2]
        self.wfile.write(half)
        self.wfile.flush()
        self.connection.shutdown(socket.SHUT_RDWR)
        return 200, len(half)


class S3Server(ThreadingHTTPServer):
    request_queue_size = 8
    allow_reuse_address = True
    daemon_threads = True


class DataServer:
    """Owns the S3 listener; an outage closes it and a restore binds the
    same port again, keeping the dataset, rules and log."""

    def __init__(self, state, port):
        self.state = state
        self.port = port
        self.server = None
        self.outage = False
        self.lock = threading.Lock()

    def start(self):
        self.server = S3Server((HOST, self.port), S3Handler)
        self.server.state = self.state
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.2}, daemon=True).start()

    def stop(self):
        self.server.shutdown()
        self.server.server_close()

    def set_outage(self, on):
        with self.lock:
            if on and not self.outage:
                self.stop()
                self.outage = True
            elif not on and self.outage:
                self.start()
                self.outage = False
            return self.outage


class StallServer:
    """A TCP port that accepts and reads but never answers. An https://
    Connection to it never finishes its TLS handshake, so the client's
    connection-establishment (TCP + TLS) deadline runs out. Plain TCP cannot
    be delayed from user space: macOS resets a connection when the listen
    queue is full instead of leaving it in SYN."""

    def __init__(self, state, port):
        self.state = state
        self.listener = socket.create_server((HOST, port), reuse_port=False)
        self.port = port
        threading.Thread(target=self.accept_loop, daemon=True).start()

    def accept_loop(self):
        while True:
            try:
                connection, _ = self.listener.accept()
            except OSError:
                return
            threading.Thread(target=self.hold, args=(connection,), daemon=True).start()

    def hold(self, connection):
        started = time.monotonic()
        entry = self.state.record({"op": "stall-connect", "port": self.port})
        log_line(f"#{entry['seq']} connection on the stall port {self.port}: holding it unanswered")
        received = 0
        connection.settimeout(HOLD_CAP_SECONDS)
        outcome = "client-closed"
        try:
            while True:
                data = connection.recv(65536)
                if not data:
                    break
                received += len(data)
        except socket.timeout:
            outcome = "cap"
        except OSError:
            outcome = "client-reset"
        finally:
            connection.close()
        elapsed = int((time.monotonic() - started) * 1000)
        self.state.finish(entry, status=0, bytes=0, received=received, ms=elapsed, outcome=outcome)
        log_line(f"#{entry['seq']} stall connection ended after {elapsed} ms ({outcome}, {received} B received)")

    def close(self):
        self.listener.close()


class ControlHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "prisena-s3-fixture-control"
    sys_version = ""

    def log_message(self, format, *args):  # noqa: A002
        pass

    def reply(self, status, payload):
        body = json.dumps(payload, indent=2).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)
        self.close_connection = True

    def body(self):
        length = int(self.headers.get("Content-Length") or 0)
        if length > 65536:
            raise ValueError("control request too large")
        return json.loads(self.rfile.read(length) or b"{}")

    def do_GET(self):
        state = self.server.state
        data = self.server.data
        path, _, query = self.path.partition("?")
        params = urllib.parse.parse_qs(query)
        try:
            since = int(params.get("since", ["0"])[0])
            limit = int(params.get("limit", ["200"])[0])
        except ValueError:
            self.reply(400, {"error": "since and limit must be integers"})
            return
        if path == "/state":
            with state.lock:
                self.reply(200, {
                    "port": data.port, "stallPort": self.server.stall_port, "outage": data.outage,
                    "held": state.waiting, "seq": state.seq, "wp3DelaySeconds": state.wp3_delay,
                    "rules": [rule.describe() for rule in state.rules],
                    "buckets": {name: len(objects) for name, objects in state.buckets.items()},
                    "log": str(state.log_path),
                })
        elif path == "/log":
            with state.lock:
                entries = [e for e in state.entries if e["seq"] > since][:limit]
            self.reply(200, {"entries": entries})
        elif path == "/stats":
            self.reply(200, state.stats(since))
        else:
            self.reply(404, {"error": "unknown path"})

    def do_POST(self):
        state = self.server.state
        data = self.server.data
        # A web page can send a simple cross-site POST to a loopback port;
        # requiring JSON forces a CORS preflight it cannot pass, and a
        # browser always names its Origin. `ctl` sends neither problem.
        if self.headers.get("Origin") is not None:
            self.reply(403, {"error": "requests from a browser origin are refused"})
            return
        if self.headers.get("Content-Type", "").split(";")[0].strip().lower() != "application/json":
            self.reply(415, {"error": "the control API takes Content-Type: application/json"})
            return
        try:
            request = self.body()
            if self.path == "/rules":
                self.reply(200, state.add_rule(request))
            elif self.path == "/rules/clear":
                self.reply(200, {"removed": state.clear_rules()})
            elif self.path == "/release":
                self.reply(200, {"released": state.release()})
            elif self.path == "/outage":
                on = data.set_outage(bool(request.get("on")))
                log_line(f"outage {'on: the S3 port is closed' if on else 'off: the S3 port listens again'}")
                self.reply(200, {"outage": on})
            elif self.path == "/objects":
                self.reply(200, state.edit(request))
            elif self.path == "/oracle/rewrite":
                if request != {}:
                    raise ValueError("the test oracle rewrite takes an empty object")
                self.reply(200, state.rewrite_oracle())
            elif self.path == "/mark":
                entry = state.record({"mark": str(request.get("label", ""))[:200]})
                log_line(f"mark #{entry['seq']} {entry['mark']!r}")
                self.reply(200, {"seq": entry["seq"]})
            else:
                self.reply(404, {"error": "unknown path"})
        except (ValueError, KeyError, json.JSONDecodeError) as error:
            self.reply(400, {"error": str(error)})


def check_port(port):
    if not 1024 <= port <= 65535:
        raise SystemExit(f"port {port} is outside 1024-65535")


def serve(args):
    ports = [args.port, args.control_port] + ([args.stall_port] if args.stall_port else [])
    for port in ports:
        check_port(port)
    if len(set(ports)) != len(ports):
        raise SystemExit("the S3, control and stall ports must differ")
    state = State(pathlib.Path(args.log).resolve(), args.wp3_delay,
                  allow_oracle_rewrite=args.allow_oracle_rewrite)
    state.record({"mark": f"serve on {HOST}:{args.port}, control {args.control_port}, stall {args.stall_port}"})
    data = DataServer(state, args.port)
    data.start()
    stall = StallServer(state, args.stall_port) if args.stall_port else None
    control = ThreadingHTTPServer((HOST, args.control_port), ControlHandler)
    control.daemon_threads = True
    control.state = state
    control.data = data
    control.stall_port = args.stall_port or None
    # A shell may start a background job with SIGINT ignored; restore it and
    # treat SIGTERM the same way, so `kill` and Ctrl-C both shut down cleanly.
    signal.signal(signal.SIGINT, signal.default_int_handler)
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    log_line(f"S3 endpoint http://{HOST}:{args.port} (path style), control http://{HOST}:{args.control_port}"
             + (f", stall https://{HOST}:{args.stall_port}" if stall else "") + f", log {state.log_path}")
    try:
        control.serve_forever(poll_interval=0.2)
    except KeyboardInterrupt:
        log_line("stopping")
    finally:
        state.release()
        control.server_close()
        if stall:
            stall.close()
        if not data.outage:
            data.stop()
        state.close()


def call(args, method, path, payload=None):
    data = None if payload is None else json.dumps(payload).encode()
    request = urllib.request.Request(f"http://{HOST}:{args.control_port}{path}", data=data, method=method,
                                     headers={"Content-Type": "application/json"})
    # The control address is fixed loopback; never send it through ambient
    # environment/system proxies, even when NO_PROXY has not been configured.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with opener.open(request, timeout=30) as response:
            return json.loads(response.read())
    except urllib.error.HTTPError as error:
        raise SystemExit(f"control error {error.code}: {error.read().decode(errors='replace')}")
    except urllib.error.URLError as error:
        raise SystemExit(f"cannot reach the control port {args.control_port}: {error.reason}")


def ctl(args):
    command = args.command
    if command == "state":
        result = call(args, "GET", "/state")
    elif command == "add":
        spec = {"kind": args.kind}
        for name in ("bucket", "prefix", "op", "count", "seconds", "code", "variant", "bytes", "chunk", "max"):
            value = getattr(args, name)
            if value is not None:
                spec[name] = value
        if args.retry_after is not None:
            spec["retryAfter"] = args.retry_after
        result = call(args, "POST", "/rules", spec)
    elif command == "clear":
        result = call(args, "POST", "/rules/clear", {})
    elif command == "release":
        result = call(args, "POST", "/release", {})
    elif command == "rewrite-oracle":
        result = call(args, "POST", "/oracle/rewrite", {})
    elif command == "outage":
        result = call(args, "POST", "/outage", {"on": args.switch == "on"})
    elif command in ("put", "delete"):
        payload = {"op": command, "bucket": args.bucket, "key": args.key}
        if command == "put" and args.size is not None:
            payload["size"] = args.size
        result = call(args, "POST", "/objects", payload)
    elif command == "rename":
        result = call(args, "POST", "/objects", {"op": "rename", "bucket": args.bucket,
                                                 "key": args.key, "to": args.to})
    elif command == "mark":
        result = call(args, "POST", "/mark", {"label": args.label})
    elif command == "log":
        result = call(args, "GET", f"/log?since={args.since}&limit={args.limit}")
    else:
        result = call(args, "GET", f"/stats?since={args.since}")
    print(json.dumps(result, indent=2, ensure_ascii=False))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="mode", required=True)
    s = sub.add_parser("serve", help="run the endpoint in the foreground (Ctrl-C stops it)")
    s.add_argument("--port", type=int, default=19084, help="S3 port on 127.0.0.1 (default 19084)")
    s.add_argument("--control-port", type=int, default=19085, help="control port on 127.0.0.1 (default 19085)")
    s.add_argument("--stall-port", type=int, default=19086,
                   help="port that accepts and never answers, for an https:// Connection whose TLS handshake "
                        "must time out (default 19086; 0 disables it)")
    s.add_argument("--log", default=str(HERE / "work" / "requests.jsonl"), help="JSON-lines request log")
    s.add_argument("--wp3-delay", type=float, default=10.0,
                   help="seconds a wp3 listing under slow/ waits, as the WP3 smoke server (default 10)")
    s.add_argument("--allow-oracle-rewrite", action="store_true",
                   help="allow one in-memory rewrite of the fixed test object")
    c = sub.add_parser("ctl", help="drive a running endpoint")
    c.add_argument("--control-port", type=int, default=19085)
    cs = c.add_subparsers(dest="command", required=True)
    cs.add_parser("state", help="ports, outage, held responses and rules")
    add = cs.add_parser("add", help="add a rule; matching LISTs use it until --count runs out or `clear`")
    add.add_argument("kind", choices=sorted(RESPONSE_KINDS | MODIFIER_KINDS))
    add.add_argument("--bucket")
    add.add_argument("--prefix", help="match requests whose prefix starts with this")
    add.add_argument("--op", choices=RULE_OPERATIONS)
    add.add_argument("--count", type=int, help="apply to this many matching requests (default: until cleared)")
    add.add_argument("--seconds", type=float, help="hold time (hold-headers, hold-body); omit to hold until release")
    add.add_argument("--code", type=int, help="HTTP status (status)")
    add.add_argument("--retry-after", help="N seconds, date+N / date-N (HTTP-date), or any other literal text")
    add.add_argument("--variant", choices=sorted(MALFORMED), help="malformed body variant")
    add.add_argument("--bytes", type=int, help="oversized body size (default 16 MiB)")
    add.add_argument("--chunk", type=int, help="chunk size in bytes (chunked)")
    add.add_argument("--max", type=int, help="largest page (page-cap)")
    cs.add_parser("clear", help="remove every rule")
    cs.add_parser("release", help="release every held response")
    cs.add_parser("rewrite-oracle", help="replace the test oracle once when the running fixture opts in")
    p = cs.add_parser("outage", help="on closes the S3 port (connections refused); off binds it again")
    p.add_argument("switch", choices=["on", "off"])
    for name in ("put", "delete"):
        p = cs.add_parser(name, help="add or update (put) / remove (delete) an object")
        p.add_argument("key")
        p.add_argument("--bucket", default="owner")
        if name == "put":
            p.add_argument("--size", type=int)
    p = cs.add_parser("rename")
    p.add_argument("key")
    p.add_argument("to")
    p.add_argument("--bucket", default="owner")
    p = cs.add_parser("mark", help="write a marker into the log and print its sequence number")
    p.add_argument("label", nargs="?", default="")
    p = cs.add_parser("log")
    p.add_argument("--since", type=int, default=0)
    p.add_argument("--limit", type=int, default=200)
    p = cs.add_parser("stats")
    p.add_argument("--since", type=int, default=0)
    args = parser.parse_args()
    if args.mode == "serve":
        serve(args)
    else:
        ctl(args)


if __name__ == "__main__":
    main()
