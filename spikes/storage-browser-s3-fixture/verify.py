#!/usr/bin/env python3
"""Starts s3_fixture.py on spare loopback ports and checks every scenario
with a plain HTTP client. Writes one JSON record and exits 1 on any failure.

    python3 -I verify.py [--port 19184] [--control-port 19185] [--stall-port 19186] [--out FILE]
"""

import argparse
from collections import deque
from contextlib import closing
import datetime
import email.utils
import http.client
import json
import os
import pathlib
import platform
import shutil
import signal
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import xml.etree.ElementTree as ET

HERE = pathlib.Path(__file__).resolve().parent
FIXTURE = HERE / "s3_fixture.py"
NS = "{http://s3.amazonaws.com/doc/2006-03-01/}"
HOST = "127.0.0.1"
SECRET_MARKERS = ("AKIDVERIFYMARKER", "SIGNATUREVERIFYMARKER", "TOKENVERIFYMARKER")


def driver_decode(text):
    """The Storage Browser S3 Driver's form-style key decoding (xml.rs
    decode_key): '+' is a space, %XX a byte; None for a broken escape."""
    data = text.encode("ascii") if isinstance(text, str) else text
    out = bytearray()
    i = 0
    while i < len(data):
        byte = data[i]
        i += 1
        if byte != 0x25:
            out.append(0x20 if byte == 0x2B else byte)
            continue
        pair = data[i: i + 2]
        if len(pair) < 2:
            return None
        try:
            out.append(int(pair.decode("ascii"), 16))
        except ValueError:
            return None
        i += 2
    return bytes(out)


class Fixture:
    def __init__(self, port, control_port, stall_port, log_path):
        self.port = port
        self.control_port = control_port
        self.stall_port = stall_port
        self.log_path = log_path.resolve()
        self.process = subprocess.Popen(
            [sys.executable, "-I", str(FIXTURE), "serve", "--port", str(port), "--control-port",
             str(control_port), "--stall-port", str(stall_port), "--log", str(self.log_path), "--wp3-delay", "2"],
            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        self.stderr = deque(maxlen=20)
        self.reader = threading.Thread(target=self._drain, daemon=True)
        try:
            self.reader.start()
            self._await_ready()
        except BaseException:
            self.close()
            raise

    def _await_ready(self):
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            if self.process.poll() is not None:
                raise SystemExit(f"fixture exited during startup (exit {self.process.returncode})")
            try:
                state = self.control("GET", "/state", timeout=0.5, limit=16_384)
            except (OSError, http.client.HTTPException):
                time.sleep(0.1)
                continue
            except (AssertionError, ValueError):
                raise SystemExit("control port did not return a fixture readiness record") from None
            if (not isinstance(state, dict) or state.get("log") != str(self.log_path)
                    or state.get("port") != self.port or state.get("stallPort") != (self.stall_port or None)
                    or self.process.poll() is not None):
                raise SystemExit("control port did not identify this fixture run")
            return
        raise SystemExit("fixture did not start: " + "".join(self.stderr))

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
        self.process.wait(10)
        if self.reader.ident is not None:
            self.reader.join()
        self.process.stderr.close()

    def require_live(self):
        if self.process.poll() is not None:
            raise SystemExit("owned fixture exited during verification")

    def raw_control(self, method, path, body=None, headers=None):
        self.require_live()
        connection = http.client.HTTPConnection(HOST, self.control_port, timeout=30)
        connection.request(method, path, body=body, headers=headers or {})
        response = connection.getresponse()
        status, data = response.status, response.read()
        connection.close()
        return status, data

    def _drain(self):
        for line in self.process.stderr:
            self.stderr.append(line)

    def control(self, method, path, payload=None, *, timeout=30, limit=None):
        self.require_live()
        body = None if payload is None else json.dumps(payload)
        with closing(http.client.HTTPConnection(HOST, self.control_port, timeout=timeout)) as connection:
            connection.request(method, path, body=body, headers={"Content-Type": "application/json"})
            response = connection.getresponse()
            raw = response.read() if limit is None else response.read(limit + 1)
        if limit is not None and len(raw) > limit:
            raise ValueError("control response exceeds its bound")
        data = json.loads(raw)
        if response.status != 200:
            raise AssertionError(f"control {path}: {response.status} {data}")
        return data

    def rule(self, **spec):
        if "retry_after" in spec:
            spec["retryAfter"] = spec.pop("retry_after")
        return self.control("POST", "/rules", spec)

    def get(self, path, headers=None, timeout=30, method="GET"):
        self.require_live()
        connection = http.client.HTTPConnection(HOST, self.port, timeout=timeout)
        started = time.monotonic()
        connection.request(method, path, headers=headers or {})
        response = connection.getresponse()
        body = response.read()
        elapsed = time.monotonic() - started
        headers = {k.lower(): v for k, v in response.getheaders()}
        connection.close()
        return response.status, headers, body, elapsed


def query(bucket, **params):
    params.setdefault("list-type", "2")
    return f"/{bucket}?" + urllib.parse.urlencode(params, quote_via=urllib.parse.quote)


def parse(body):
    root = ET.fromstring(body)
    keys = [e.findtext(f"{NS}Key") for e in root.findall(f"{NS}Contents")]
    prefixes = [e.findtext(f"{NS}Prefix") for e in root.findall(f"{NS}CommonPrefixes")]
    return root, keys, prefixes


def text(root, name):
    return root.findtext(f"{NS}{name}")


def expected_names():
    sys.path.insert(0, str(HERE))
    import s3_fixture  # noqa: E402 - the dataset is the fixture's own
    return sorted(k for k in s3_fixture.dataset()["owner"] if k.startswith(b"names/"))


def run(args):
    work = pathlib.Path(tempfile.mkdtemp(prefix="s3-fixture-verify-"))
    fx = None
    try:
        fx = Fixture(args.port, args.control_port, args.stall_port, work / "requests.jsonl")
        return checks(args, fx, work / "requests.jsonl")
    finally:
        # Whatever happened, no fixture keeps listening and no scratch stays.
        try:
            if fx is not None:
                fx.close()
        finally:
            shutil.rmtree(work, ignore_errors=True)


def checks(args, fx, log_path):
    results = []

    def record(name, ok, detail, started):
        results.append({"check": name, "ok": ok, "seconds": round(time.monotonic() - started, 3),
                        "detail": detail})
        print(f"{'PASS' if ok else 'FAIL'} {name}: {detail}", flush=True)

    def check(name, function):
        fx.require_live()
        started = time.monotonic()
        try:
            detail = function()
            ok = True
        except Exception as error:  # record and continue
            detail = f"{error.__class__.__name__}: {error}"
            ok = False
        fx.control("POST", "/rules/clear", {})
        fx.control("POST", "/outage", {"on": False})
        record(name, ok, detail, started)

    def listing_pages(prefix, **extra):
        pages, token = [], None
        while True:
            params = {"prefix": prefix, "max-keys": "1000", "encoding-type": "url", **extra}
            if token:
                params["continuation-token"] = token
            status, _, body, _ = fx.get(query("owner", **params))
            assert status == 200, status
            root, keys, prefixes = parse(body)
            pages.append((root, keys, prefixes))
            token = text(root, "NextContinuationToken")
            if text(root, "IsTruncated") != "true":
                assert token is None
                return pages
            assert token

    def bind():
        fx.require_live()
        for port in (fx.port, fx.control_port, fx.stall_port):
            out = subprocess.run(
                ["lsof", "-anP", "-p", str(fx.process.pid), f"-iTCP:{port}", "-sTCP:LISTEN"],
                capture_output=True, text=True, check=True,
            ).stdout
            assert f"127.0.0.1:{port} (LISTEN)" in out and f"*:{port}" not in out, out
        return "the fixture process owns all three loopback listeners"

    def list_buckets():
        status, _, body, _ = fx.get("/")
        names = [e.text for e in ET.fromstring(body).iter(f"{NS}Name")]
        assert status == 200 and names == ["owner", "wp3"], (status, names)
        return "ListBuckets: owner, wp3"

    def head_bucket():
        status, headers, _, _ = fx.get("/owner", method="HEAD")
        missing, _, _, _ = fx.get("/missing", method="HEAD")
        assert status == 200 and headers.get("x-amz-bucket-region") == "us-east-1", (status, headers)
        assert missing == 404, missing
        return "HEAD owner 200 with x-amz-bucket-region us-east-1; unknown bucket 404"

    def root_listing():
        status, _, body, _ = fx.get(query("owner", delimiter="/", **{"encoding-type": "url"}))
        root, keys, prefixes = parse(body)
        assert status == 200 and text(root, "EncodingType") == "url", body[:200]
        assert prefixes == ["big/", "dirs/", "meta/", "names/", "oracle/", "page500/"], prefixes
        assert keys == ["README.txt"], keys
        status, _, body, _ = fx.get(query("owner", delimiter="/"))
        assert text(ET.fromstring(body), "EncodingType") is None
        return "echoes <EncodingType>url</EncodingType> only when requested; 6 prefixes + README.txt"

    def pagination():
        pages = listing_pages("big/")
        keys = [k for _, page, _ in pages for k in page]
        counts = [len(page) for _, page, _ in pages]
        raw = [driver_decode(k) for k in keys]
        assert counts == [1000] * 5 and len(set(raw)) == 5000 and raw == sorted(raw), counts
        assert all(text(root, "KeyCount") == "1000" for root, _, _ in pages)
        return "big/: 5 pages x 1000 keys, 5000 unique, byte order, KeyCount set"

    def page500():
        pages = listing_pages("page500/")
        assert len(pages) == 1 and len(pages[0][1]) == 500, [len(p[1]) for p in pages]
        return "page500/: one native page of exactly 500 keys, not truncated"

    def start_after():
        status, _, body, _ = fx.get(query("owner", prefix="big/", **{"start-after": "big/part-04997.parquet"}))
        _, keys, _ = parse(body)
        assert keys == ["big/part-04998.parquet", "big/part-04999.parquet"], keys
        return "start-after returns the 2 keys after big/part-04997.parquet"

    def directories():
        status, _, body, _ = fx.get(query("owner", prefix="dirs/", delimiter="/"))
        _, keys, prefixes = parse(body)
        assert keys == [] and prefixes == [f"dirs/d{i}/" for i in range(8)], prefixes
        status, _, body, _ = fx.get(query("owner", prefix="dirs/d3/", delimiter="/"))
        assert len(parse(body)[1]) == 120
        return "dirs/: 8 directories of 120 keys each"

    def names_url():
        status, _, body, _ = fx.get(query("owner", prefix="names/", **{"encoding-type": "url"}))
        _, keys, _ = parse(body)
        decoded = sorted(driver_decode(k) for k in keys)
        expected = expected_names()
        assert decoded == expected, (len(decoded), len(expected))
        assert "names/with+space.txt" in keys and "names/plus%2Bsign.txt" in keys
        assert any(k.endswith("raw-%FF.bin") for k in keys)
        lengths = sorted(len(d) for d in decoded)[-2:]
        assert lengths == [1024, 1025], lengths
        return f"{len(keys)} names decode to their exact bytes (raw 0xFF/0xE9/0x01, NFC/NFD, 1024 and 1025-byte keys)"

    def names_plain():
        status, _, body, _ = fx.get(query("owner", prefix="names/"))
        _, keys, _ = parse(body)
        entry = fx.control("GET", "/log?since=0&limit=100000")["entries"][-1]
        assert len(keys) == len(expected_names()) - 3, len(keys)
        assert entry.get("skippedUnrepresentable") == 3, entry
        return "without encoding-type the 3 keys XML 1.0 cannot carry are left out and counted in the log"

    def request_log():
        before = fx.control("GET", "/state")["seq"]
        fx.get(query("owner", prefix="meta/"), headers={
            "Authorization": f"AWS4-HMAC-SHA256 Credential={SECRET_MARKERS[0]}/x, Signature={SECRET_MARKERS[1]}",
            "x-amz-security-token": SECRET_MARKERS[2]})
        entries = fx.control("GET", f"/log?since={before}")["entries"]
        stats = fx.control("GET", f"/stats?since={before}")
        assert len(entries) == 1 and entries[0]["signed"] and entries[0]["token"], entries
        assert stats["lists"] == 1 and stats["signed"] == 1, stats
        log_text = log_path.read_text()
        assert not any(marker in log_text for marker in SECRET_MARKERS)
        assert entries[0]["seq"] == before + 1 and "done" in log_text
        return "LIST logged with signed/token flags and status; no header value reaches the log file"

    def edits():
        fx.control("POST", "/objects", {"op": "put", "key": "meta/d.csv", "size": 5})
        status, _, body, _ = fx.get(query("owner", prefix="meta/"))
        before = {e.findtext(f"{NS}Key"): (e.findtext(f"{NS}ETag"), e.findtext(f"{NS}Size"))
                  for e in ET.fromstring(body).findall(f"{NS}Contents")}
        fx.control("POST", "/objects", {"op": "put", "key": "meta/a.csv", "size": 99})
        fx.control("POST", "/objects", {"op": "rename", "key": "meta/b.csv", "to": "meta/b2.csv"})
        fx.control("POST", "/objects", {"op": "delete", "key": "meta/c.csv"})
        status, _, body, _ = fx.get(query("owner", prefix="meta/"))
        after = {e.findtext(f"{NS}Key"): (e.findtext(f"{NS}ETag"), e.findtext(f"{NS}Size"))
                 for e in ET.fromstring(body).findall(f"{NS}Contents")}
        assert "meta/d.csv" in before and sorted(after) == ["meta/a.csv", "meta/b2.csv", "meta/d.csv"], after
        assert after["meta/a.csv"][1] == "99" and after["meta/a.csv"][0] != before["meta/a.csv"][0]
        return "put (new and changed metadata), rename and delete show in the next LIST"

    def wp3():
        _, _, body, fast = fx.get(query("wp3", delimiter="/", **{"encoding-type": "url"}))
        status, _, slow_body, slow = fx.get(query("wp3", prefix="slow/", delimiter="/",
                                                  **{"encoding-type": "url"}))
        assert parse(body)[2] == ["slow/"] and fast < 1, (parse(body), fast)
        assert parse(slow_body)[1] == ["slow/late.parquet"] and slow >= 2, slow
        return f"wp3 root {fast:.2f} s; slow/ answered after {slow:.2f} s (verify uses --wp3-delay 2)"

    def hold_headers_timed():
        fx.rule(kind="hold-headers", prefix="big/", seconds=1.5, count=1)
        _, _, _, held = fx.get(query("owner", prefix="big/", **{"max-keys": "10"}))
        _, _, _, after = fx.get(query("owner", prefix="big/", **{"max-keys": "10"}))
        assert held >= 1.5 and after < 1, (held, after)
        return f"held {held:.2f} s once, then {after:.3f} s (count consumed)"

    def hold_headers_release():
        fx.rule(kind="hold-headers", prefix="big/", count=1)
        box = {}
        worker = threading.Thread(target=lambda: box.update(r=fx.get(query("owner", prefix="big/", **{"max-keys": "5"}))))
        worker.start()
        time.sleep(1.0)
        held = fx.control("GET", "/state")["held"]
        assert worker.is_alive() and held == 1, held
        released_at = time.monotonic()
        assert fx.control("POST", "/release", {})["released"] == 1
        worker.join(5)
        assert not worker.is_alive() and box["r"][0] == 200
        return f"held until release; answered {time.monotonic() - released_at:.3f} s after `release`"

    def hold_body():
        fx.rule(kind="hold-body", prefix="big/", seconds=1.5, count=1)
        sock = socket.create_connection((HOST, fx.port), timeout=10)
        started = time.monotonic()
        sock.sendall(f"GET {query('owner', prefix='big/', **{'max-keys': '50'})} HTTP/1.1\r\nHost: x\r\n\r\n".encode())
        first = sock.recv(1)
        first_at = time.monotonic() - started
        data = first
        while chunk := sock.recv(65536):
            data += chunk
        done = time.monotonic() - started
        sock.close()
        head, _, body = data.partition(b"\r\n\r\n")
        assert first == b"H" and first_at < 0.5 and done >= 1.5, (first_at, done)
        assert len(parse(body)[1]) == 50
        return f"status line after {first_at:.3f} s, body complete after {done:.2f} s"

    def status_cases():
        lines = []
        fx.rule(kind="status", code=503, retry_after="1", count=3)
        codes = []
        for _ in range(4):
            status, headers, body, _ = fx.get(query("owner", prefix="meta/"))
            codes.append((status, headers.get("retry-after")))
        assert codes == [(503, "1")] * 3 + [(200, None)], codes
        assert b"<Code>SlowDown</Code>" in fx_last_error(503)
        lines.append("3 x 503 Retry-After: 1 then 200")
        for value, expect in (("date+5", "future"), ("date-5", "past"), ("soon", "literal"), ("120", "literal")):
            fx.rule(kind="status", code=429, retry_after=value, count=1)
            status, headers, _, _ = fx.get(query("owner", prefix="meta/"))
            header = headers.get("retry-after")
            assert status == 429 and header, (status, header)
            if expect == "literal":
                assert header == value, header
            else:
                delta = email.utils.parsedate_to_datetime(header).timestamp() - time.time()
                assert (3 <= delta <= 7) if expect == "future" else (-7 <= delta <= -3), (header, delta)
            lines.append(f"429 Retry-After {value} -> {header!r}")
        for code, s3code in ((403, "AccessDenied"), (401, "Unauthorized")):
            fx.rule(kind="status", code=code, count=1)
            status, _, body, _ = fx.get(query("owner", prefix="meta/"))
            assert status == code and f"<Code>{s3code}</Code>".encode() in body, (status, body[:120])
            assert fx.get(query("owner", prefix="meta/"))[0] == 200
            lines.append(f"{code} {s3code} once, then 200")
        return "; ".join(lines)

    def fx_last_error(code):
        fx.rule(kind="status", code=code, count=1)
        return fx.get(query("owner", prefix="meta/"))[2]

    def malformed():
        found = []
        for variant in ("truncated", "wrong-root", "doctype", "bad-truncated", "token-mismatch"):
            fx.rule(kind="malformed", variant=variant, count=1)
            status, _, body, _ = fx.get(query("owner", prefix="meta/", **{"encoding-type": "url"}))
            assert status == 200
            if variant == "truncated":
                try:
                    ET.fromstring(body)
                    raise AssertionError("truncated body parsed")
                except ET.ParseError:
                    pass
            elif variant == "wrong-root":
                assert ET.fromstring(body).tag == "Other"
            elif variant == "doctype":
                assert b"<!DOCTYPE ListBucketResult [<!ENTITY" in body
            elif variant == "bad-truncated":
                assert text(ET.fromstring(body), "IsTruncated") == "maybe"
            else:
                root = ET.fromstring(body)
                assert text(root, "IsTruncated") == "true" and text(root, "NextContinuationToken") is None
            found.append(variant)
        return "200 with " + ", ".join(found)

    def oversized():
        fx.rule(kind="oversized", count=1)
        status, headers, body, _ = fx.get(query("owner", prefix="meta/"))
        assert status == 200 and headers["content-length"] == str(16 * 1024 * 1024) and len(body) == 16 * 1024 * 1024
        fx.rule(kind="oversized", bytes=9 * 1024 * 1024, count=1)
        fx.rule(kind="chunked", chunk=65536, count=1)
        status, headers, body, _ = fx.get(query("owner", prefix="meta/"))
        assert headers.get("transfer-encoding") == "chunked" and "content-length" not in headers
        assert len(body) == 9 * 1024 * 1024
        return "16 MiB with Content-Length; 9 MiB chunked without Content-Length"

    def chunked_page():
        _, _, plain, _ = fx.get(query("owner", prefix="big/", **{"encoding-type": "url"}))
        fx.rule(kind="chunked", chunk=1000, count=1)
        status, headers, body, _ = fx.get(query("owner", prefix="big/", **{"encoding-type": "url"}))
        assert headers.get("transfer-encoding") == "chunked" and body == plain
        return f"1000-key page sent in 1000-byte chunks, identical to the plain body ({len(body)} B)"

    def no_echo():
        fx.rule(kind="no-echo", count=1)
        _, _, body, _ = fx.get(query("owner", prefix="names/", **{"encoding-type": "url"}))
        root, keys, _ = parse(body)
        assert text(root, "EncodingType") is None and "names/with+space.txt" in keys
        return "keys stay url-encoded, <EncodingType> left out"

    def bad_encoding():
        fx.rule(kind="bad-encoding", count=1)
        _, _, body, _ = fx.get(query("owner", prefix="meta/", **{"encoding-type": "url"}))
        _, keys, _ = parse(body)
        broken = [k for k in keys if driver_decode(k) is None]
        assert broken == ["meta/bad%ZZ.bin", "meta/trunc%E"], broken
        return "adds meta/bad%ZZ.bin and meta/trunc%E, which the Driver's decoder refuses"

    def raw_bytes():
        fx.rule(kind="raw-bytes", count=1)
        _, _, body, _ = fx.get(query("owner", prefix="names/", **{"encoding-type": "url"}))
        assert b"raw-\xff.bin" in body and b"ctl-\x01.bin" in body
        try:
            ET.fromstring(body)
            raise AssertionError("raw bytes parsed")
        except ET.ParseError:
            pass
        return "raw 0xFF, 0xE9 and 0x01 bytes in the XML; not well-formed"

    def truncate_body():
        fx.rule(kind="truncate-body", count=1)
        try:
            fx.get(query("owner", prefix="big/"))
            raise AssertionError("complete body")
        except http.client.IncompleteRead as error:
            return f"connection closed after {len(error.partial)} of the declared bytes"

    def page_cap():
        fx.rule(kind="page-cap", max=500)
        pages = listing_pages("big/")
        assert [len(p[1]) for p in pages] == [500] * 10
        return "max-keys 1000 answered in 10 pages of 500"

    def outage():
        fx.control("POST", "/outage", {"on": True})
        try:
            socket.create_connection((HOST, fx.port), timeout=2).close()
            raise AssertionError("connected during outage")
        except ConnectionRefusedError:
            pass
        fx.control("POST", "/outage", {"on": False})
        status, _, _, _ = fx.get(query("owner", prefix="meta/"))
        assert status == 200
        return "connection refused during outage; LIST 200 after restore, same log"

    def tls_stall():
        before = fx.control("GET", "/state")["seq"]
        context = ssl.create_default_context()
        started = time.monotonic()
        raw = socket.create_connection((HOST, fx.stall_port), timeout=3)
        connected = time.monotonic() - started
        try:
            context.wrap_socket(raw, server_hostname="127.0.0.1")
            raise AssertionError("TLS handshake completed")
        except (socket.timeout, TimeoutError) as error:
            waited = time.monotonic() - started
            reason = str(error)
        finally:
            raw.close()
        time.sleep(0.5)
        entries = fx.control("GET", f"/log?since={before}")["entries"]
        stall = [e for e in entries if e.get("op") == "stall-connect"]
        assert connected < 0.5 and 2.9 <= waited < 4, (connected, waited)
        assert len(stall) == 1 and stall[0].get("received", 0) > 0 and stall[0].get("outcome") == "client-closed", stall
        _, _, _, after = fx.get(query("owner", prefix="meta/"))
        return (f"TCP accepted in {connected:.3f} s; TLS handshake timed out after {waited:.1f} s ({reason}); "
                f"the fixture logged {stall[0]['received']} B of ClientHello and the client's close; "
                f"the S3 port kept answering ({after:.3f} s)")

    def precedence():
        lines = []
        first = fx.rule(kind="status", code=429)
        second = fx.rule(kind="status", code=429, retry_after="soon")
        status, headers, _, _ = fx.get(query("owner", prefix="meta/"))
        rules = fx.control("GET", "/state")["rules"]
        assert second["replaced"] == [first["id"]] and len(rules) == 1, (second, rules)
        assert status == 429 and headers.get("retry-after") == "soon", (status, headers)
        lines.append("the same family and scope replaces (429 then 429 + Retry-After soon: one rule, soon sent)")
        fx.control("POST", "/rules/clear", {})
        fx.rule(kind="hold-headers", seconds=2)
        fx.rule(kind="hold-body", seconds=1, count=1)
        sock = socket.create_connection((HOST, fx.port), timeout=10)
        started = time.monotonic()
        sock.sendall(f"GET {query('owner', prefix='meta/')} HTTP/1.1\r\nHost: x\r\n\r\n".encode())
        first_byte = sock.recv(1)
        first_at = time.monotonic() - started
        while sock.recv(65536):
            pass
        sock.close()
        assert first_byte == b"H" and first_at < 0.5, first_at
        lines.append(f"newest response kind wins (hold-body over an older hold-headers; status line after {first_at:.3f} s)")
        fx.control("POST", "/rules/clear", {})
        older = fx.rule(kind="status", code=503, prefix="big/", count=1)
        newer = fx.rule(kind="status", code=401, count=1)
        assert newer["shadows"] == [older["id"]], newer
        codes = [fx.get(query("owner", prefix="big/", **{"max-keys": "1"}))[0] for _ in range(3)]
        assert codes == [401, 503, 200], codes
        lines.append("a shadowed rule keeps its count: big/ answered 401, then 503, then 200")
        fx.control("POST", "/rules/clear", {})
        fx.rule(kind="chunked", chunk=1000)
        replaced = fx.rule(kind="chunked", chunk=2000)
        assert len(fx.control("GET", "/state")["rules"]) == 1 and replaced["replaced"]
        lines.append("a repeated modifier replaces the earlier one")
        return "; ".join(lines)

    def control_hardening():
        status, body = fx.raw_control("GET", "/log?since=abc")
        assert status == 400 and b"integers" in body, (status, body)
        status, _ = fx.raw_control("POST", "/rules/clear", body="{}", headers={"Content-Type": "text/plain"})
        assert status == 415, status
        status, _ = fx.raw_control("POST", "/outage", body='{"on": true}', headers={
            "Content-Type": "application/json", "Origin": "http://example.test"})
        assert status == 403, status
        state = fx.control("GET", "/state")
        assert state["outage"] is False and fx.get(query("owner", prefix="meta/"))[0] == 200
        return "non-integer since/limit -> 400; non-JSON POST -> 415; POST with an Origin -> 403; state unchanged"

    def cli():
        def run_ctl(*arguments):
            fx.require_live()
            command = [sys.executable, "-I", str(FIXTURE), "ctl", "--control-port", str(fx.control_port)]
            return json.loads(subprocess.run(
                command + list(arguments), capture_output=True, text=True, check=True,
            ).stdout)

        state = run_ctl("state")
        mark = run_ctl("mark", "verify")["seq"]
        added = run_ctl("add", "status", "--code", "503", "--retry-after", "1", "--count", "1")
        status = fx.get(query("owner", prefix="meta/"))[0]
        stats = run_ctl("stats", "--since", str(mark))
        assert state["port"] == fx.port and added["remaining"] == 1 and status == 503
        assert stats["lists"] == 1 and stats["byStatus"] == {"503": 1}, stats
        return "ctl state / mark / add / stats work from the command line"

    started = time.monotonic()
    record("bind-loopback-only", True, bind(), started)
    for name, function in (
        ("list-buckets", list_buckets), ("head-bucket", head_bucket),
        ("root-listing-echo", root_listing), ("pagination-5000", pagination), ("page-500", page500),
        ("start-after", start_after), ("directories", directories), ("names-url-encoding", names_url),
        ("names-plain-xml", names_plain), ("request-log", request_log), ("object-edits", edits),
        ("wp3-slow-prefix", wp3), ("hold-headers-timed", hold_headers_timed),
        ("hold-headers-until-release", hold_headers_release), ("hold-body", hold_body),
        ("status-and-retry-after", status_cases), ("malformed-bodies", malformed), ("oversized", oversized),
        ("chunked-page", chunked_page), ("no-encoding-echo", no_echo), ("bad-encoding", bad_encoding),
        ("raw-bytes", raw_bytes), ("truncate-body", truncate_body), ("page-cap", page_cap),
        ("outage-and-restore", outage), ("tls-handshake-stall", tls_stall), ("rule-precedence", precedence),
        ("control-api-hardening", control_hardening), ("ctl-cli", cli),
    ):
        check(name, function)

    fx.process.send_signal(signal.SIGINT)
    try:
        fx.process.wait(10)
        stopped = True
    except subprocess.TimeoutExpired:
        fx.process.kill()
        fx.process.wait(10)
        stopped = False
    closed_ports = []
    for port in (fx.port, fx.control_port, fx.stall_port):
        try:
            with socket.create_connection((HOST, port), timeout=1):
                pass
        except OSError:
            closed_ports.append(port)
    closed = len(closed_ports) == 3
    results.append({"check": "shutdown", "ok": stopped and closed, "seconds": 0,
                    "detail": f"SIGINT stopped the server: {stopped}; closed ports: {closed_ports}"})
    print(f"{'PASS' if stopped and closed else 'FAIL'} shutdown", flush=True)
    lines = log_path.read_text().splitlines()
    record = {
        "recorded_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
        "python": platform.python_version(),
        "macos": platform.mac_ver()[0],
        "machine": platform.machine(),
        "fixture": "s3_fixture.py",
        "ports": {"s3": fx.port, "control": fx.control_port, "stall": fx.stall_port},
        "log_lines": len(lines),
        "passed": sum(r["ok"] for r in results),
        "failed": sum(not r["ok"] for r in results),
        "checks": results,
    }
    if args.out:
        pathlib.Path(args.out).write_text(json.dumps(record, indent=2) + "\n")
    print(f"{record['passed']} passed, {record['failed']} failed")
    return 0 if record["failed"] == 0 else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--port", type=int, default=19184)
    parser.add_argument("--control-port", type=int, default=19185)
    parser.add_argument("--stall-port", type=int, default=19186)
    parser.add_argument("--out", help="write the JSON record here")
    sys.exit(run(parser.parse_args()))


if __name__ == "__main__":
    main()
