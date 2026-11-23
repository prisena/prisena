#!/usr/bin/env python3
"""Fixed-oracle checks on an owned ephemeral loopback server, never `serve`."""
import datetime
import email.utils
import hashlib
import http.client
import importlib.util
import json
import os
import pathlib
import tempfile
import threading
from types import SimpleNamespace
import unittest
from unittest import mock
import xml.etree.ElementTree as ET

HERE = pathlib.Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("s3_fixture", HERE / "s3_fixture.py")
fixture = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(fixture)
PATH = "/owner/" + fixture.ORACLE_KEY.decode()


class OracleSourceTests(unittest.TestCase):
    def test_source_is_pinned_and_mismatch_fails_before_server_construction(self):
        oracle = fixture.parquet_oracle()
        self.assertEqual(len(oracle.body), 346_300)
        self.assertEqual(hashlib.sha256(oracle.body).hexdigest(), fixture.ORACLE_SHA256)
        self.assertEqual((oracle.body[:4], oracle.body[-4:]), (b"PAR1", b"PAR1"))
        with mock.patch.object(fixture, "ORACLE_SHA256", "0" * 64):
            with self.assertRaisesRegex(ValueError, "size/SHA256 mismatch"):
                fixture.dataset()
        with mock.patch.object(fixture, "ORACLE_SIZE", fixture.ORACLE_SIZE - 1):
            with self.assertRaisesRegex(ValueError, "size/SHA256 mismatch"):
                fixture.dataset()


class ObjectHttpTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.scratch = tempfile.TemporaryDirectory(prefix="prisena-s3-oracle-unit-")
        cls.state = fixture.State(pathlib.Path(cls.scratch.name) / "requests.jsonl", 0)
        cls.messages = []
        cls.log_patch = mock.patch.object(fixture, "log_line", cls.messages.append)
        cls.log_patch.start()

        class OwnedServer(fixture.S3Server):
            daemon_threads = False  # server_close joins every request handler

        class Handler(fixture.S3Handler):
            def do_GET(self):
                if self.path != "/state":
                    return super().do_GET()
                body = b'{"direct": true}'
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(body)
                self.close_connection = True

        cls.server = OwnedServer((fixture.HOST, 0), Handler)
        cls.server.state = cls.state
        cls.port = cls.server.server_address[1]
        assert cls.port not in (19084, 19085, 19086)
        cls.thread = threading.Thread(target=cls.server.serve_forever,
                                     kwargs={"poll_interval": 0.01})
        cls.thread.start()
        cls.oracle = cls.state.buckets["owner"][fixture.ORACLE_KEY]
        cls.etag = '"' + cls.oracle.etag + '"'
        cls.date = email.utils.format_datetime(cls.oracle.modified, usegmt=True)

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()
        cls.thread.join(2)
        try:
            assert not cls.thread.is_alive()
        finally:
            cls.state.close()
            cls.log_patch.stop()
            cls.scratch.cleanup()

    def request(self, method="GET", path=PATH, headers=()):
        connection = http.client.HTTPConnection(fixture.HOST, self.port, timeout=5)
        try:
            connection.putrequest(method, path)
            for name, value in headers:
                connection.putheader(name, value)
            connection.endheaders()
            response = connection.getresponse()
            return response.status, dict((k.lower(), v) for k, v in response.getheaders()), response.read()
        finally:
            connection.close()

    def test_full_get_head_and_list_have_the_same_real_revision(self):
        for method in ("GET", "HEAD"):
            status, headers, body = self.request(method)
            self.assertEqual(status, 200)
            self.assertEqual(headers["content-length"], str(fixture.ORACLE_SIZE))
            self.assertEqual(headers["etag"], self.etag)
            self.assertEqual(headers["last-modified"], self.date)
            self.assertEqual(headers["accept-ranges"], "bytes")
            self.assertNotIn("content-range", headers)
            self.assertEqual(body, self.oracle.body if method == "GET" else b"")
        status, _, body = self.request(path="/owner?list-type=2&delimiter=/")
        self.assertEqual(status, 200)
        prefixes = [e.findtext("{*}Prefix") for e in ET.fromstring(body).findall("{*}CommonPrefixes")]
        self.assertEqual(prefixes, ["big/", "dirs/", "meta/", "names/", "oracle/", "page500/"])
        status, _, body = self.request(path="/owner?list-type=2&prefix=oracle%2F")
        self.assertEqual(status, 200)
        entries = ET.fromstring(body).findall("{*}Contents")
        self.assertEqual(len(entries), 1)
        self.assertEqual(entries[0].findtext("{*}Key"), fixture.ORACLE_KEY.decode())
        self.assertEqual(entries[0].findtext("{*}Size"), str(fixture.ORACLE_SIZE))
        self.assertEqual(entries[0].findtext("{*}ETag"), self.etag)
        self.assertEqual(datetime.datetime.fromisoformat(entries[0].findtext("{*}LastModified")),
                         self.oracle.modified)

    def test_single_ranges_have_exact_bytes_and_s3_head_only_changes_length(self):
        size = fixture.ORACLE_SIZE
        for value, start, end in [("bytes=0-3", 0, 3), (f"bytes={size - 8}-", size - 8, size - 1),
                                  ("bytes=-8", size - 8, size - 1), ("bytes=1-1", 1, 1),
                                  (f"bytes=0-{size + 10}", 0, size - 1),
                                  (f"bytes=-{size + 10}", 0, size - 1)]:
            for method in ("GET", "HEAD"):
                with self.subTest(value=value, method=method):
                    status, headers, body = self.request(method, headers=[("Range", value)])
                    self.assertEqual(status, 206 if method == "GET" else 200)
                    self.assertEqual(headers["content-length"], str(end - start + 1))
                    self.assertEqual(headers["etag"], self.etag)
                    self.assertEqual(headers["last-modified"], self.date)
                    if method == "GET":
                        self.assertEqual(headers["content-range"], f"bytes {start}-{end}/{size}")
                        self.assertEqual(body, self.oracle.body[start:end + 1])
                    else:
                        self.assertNotIn("content-range", headers)
                        self.assertEqual(body, b"")

    def test_invalid_unsatisfiable_and_multiple_ranges_return_416(self):
        for fields in [[("Range", value)] for value in
                       (f"bytes={fixture.ORACLE_SIZE}-", "bytes=5-4", "bytes=-0", "bytes=-",
                        "bytes=", "bytes=1", "items=0-3", "bytes=0-1,4-5")
                       ] + [[("Range", "bytes=0-1"), ("Range", "bytes=4-5")]]:
            for method in ("GET", "HEAD"):
                with self.subTest(fields=fields, method=method):
                    status, headers, body = self.request(method, headers=fields)
                    self.assertEqual(status, 416)
                    self.assertEqual(headers["content-range"], f"bytes */{fixture.ORACLE_SIZE}")
                    if method == "GET":
                        self.assertEqual(int(headers["content-length"]), len(body))
                        self.assertEqual(ET.fromstring(body).findtext("Code"), "InvalidRange")
                    else:
                        self.assertEqual(body, b"")

    def test_conditions_are_strong_and_precede_range_admission(self):
        old = email.utils.format_datetime(fixture.BASE_TIME - datetime.timedelta(seconds=1), usegmt=True)
        cases = [([], 200), ([("If-Match", self.etag)], 200), ([("If-Match", "*")], 200),
                 ([("If-Match", '"other", ' + self.etag)], 200),
                 ([("If-Match", "W/" + self.etag)], 412), ([("If-Match", '"other"')], 412),
                 ([("If-Unmodified-Since", self.date)], 200), ([("If-Unmodified-Since", old)], 412),
                 ([("If-Unmodified-Since", "invalid-date")], 200),
                 ([("If-Match", self.etag), ("If-Unmodified-Since", old)], 200),
                 ([("If-Match", '"other"'), ("If-Unmodified-Since", self.date)], 412),
                 ([("If-Match", '"other"'), ("Range", "bytes=-0")], 412)]
        for fields, expected in cases:
            for method in ("GET", "HEAD"):
                with self.subTest(fields=fields, method=method):
                    status, _, body = self.request(method, headers=fields)
                    self.assertEqual(status, expected)
                    if method == "HEAD":
                        self.assertEqual(body, b"")
                    elif expected == 412:
                        self.assertEqual(ET.fromstring(body).findtext("Code"), "PreconditionFailed")

    def test_metadata_only_objects_paths_and_control_never_gain_a_body(self):
        for path in ("/owner/big/part-00000.parquet", "/wp3/slow/late.parquet",
                     "/owner//oracle/prisena-demo.parquet", "/owner/oracle/../oracle/prisena-demo.parquet",
                     PATH + "/", "/wp3/" + fixture.ORACLE_KEY.decode()):
            for method in ("GET", "HEAD"):
                self.assertEqual(self.request(method, path)[0], 404)
        self.state.edit({"op": "put", "key": "not-a-body.parquet", "size": fixture.ORACLE_SIZE,
                         "path": "/etc/passwd", "body": "not source data"})
        self.assertIsNone(self.state.buckets["owner"][b"not-a-body.parquet"].body)
        self.assertEqual(self.request(path="/owner/not-a-body.parquet")[0], 404)
        for edit in ({"op": "put", "key": fixture.ORACLE_KEY.decode()},
                     {"op": "delete", "key": fixture.ORACLE_KEY.decode()},
                     {"op": "rename", "key": fixture.ORACLE_KEY.decode(), "to": "copy.parquet"},
                     {"op": "rename", "key": "not-a-body.parquet", "to": fixture.ORACLE_KEY.decode()}):
            with self.assertRaisesRegex(ValueError, "immutable"):
                self.state.edit(edit)
        self.assertIs(self.state.buckets["owner"][fixture.ORACLE_KEY], self.oracle)
        for query in ("?versionId=other", "?partNumber=1"):
            self.assertEqual(self.request(path=PATH + query)[0], 400)

    def test_control_client_ignores_ambient_proxy_for_fixed_loopback_target(self):
        # This controlled closed-loopback proxy cannot reach an external host.
        environment = {"http_proxy": "http://127.0.0.1:1", "HTTP_PROXY": "http://127.0.0.1:1",
                       "https_proxy": "http://127.0.0.1:1", "HTTPS_PROXY": "http://127.0.0.1:1",
                       "no_proxy": "", "NO_PROXY": ""}
        with mock.patch.dict(os.environ, environment):
            result = fixture.call(SimpleNamespace(control_port=self.port), "GET", "/state")
        self.assertEqual(result, {"direct": True})

    def test_opt_in_rewrite_changes_the_live_object_and_refuses_its_old_validator(self):
        with self.assertRaisesRegex(ValueError, "immutable"):
            self.state.rewrite_oracle()
        with mock.patch.object(self.state, "allow_oracle_rewrite", True):
            try:
                changed = self.state.rewrite_oracle()
                self.assertEqual(changed, {"rewritten": True, "size": fixture.ORACLE_SIZE})
                status, headers, _ = self.request("HEAD")
                self.assertEqual(status, 200)
                self.assertNotEqual(headers["etag"], self.etag)
                self.assertEqual(self.request(headers=[("If-Match", self.etag), ("Range", "bytes=0-7")])[0], 412)
                status, _, body = self.request(headers=[("If-Match", headers["etag"]), ("Range", "bytes=0-7")])
                self.assertEqual(status, 206)
                self.assertEqual(body, self.oracle.body[:4] + bytes([self.oracle.body[4] ^ 1]) + self.oracle.body[5:8])
                with self.assertRaisesRegex(ValueError, "already rewritten"):
                    self.state.rewrite_oracle()
            finally:
                with self.state.lock:
                    self.state.buckets["owner"][fixture.ORACLE_KEY] = self.oracle
                    self.state.oracle_rewritten = False

    def test_get_object_fault_is_independent_of_head(self):
        self.state.add_rule({"kind": "status", "code": 412, "op": "get-object", "bucket": "owner", "count": 1})
        self.assertEqual(self.request("HEAD")[0], 200)
        self.assertEqual(self.request(headers=[("If-Match", self.etag), ("Range", "bytes=0-7")])[0], 412)
        self.assertEqual(self.request(headers=[("If-Match", self.etag), ("Range", "bytes=0-7")])[0], 206)

    def test_auth_and_condition_values_never_reach_logs(self):
        markers = ("AUTH_PRIVATE_MARKER", "TOKEN_PRIVATE_MARKER", "ETAG_PRIVATE_MARKER",
                   "DATE_PRIVATE_MARKER", "RANGE_PRIVATE_MARKER", "QUERY_PRIVATE_MARKER")
        fields = list(zip(("Authorization", "x-amz-security-token", "If-Match",
                           "If-Unmodified-Since", "Range"), markers))
        self.assertEqual(self.request(path=PATH + "?X-Amz-Signature=" + markers[-1], headers=fields)[0], 412)
        with self.state.lock:
            logged = self.state.log_path.read_text() + json.dumps(self.state.entries) + "\n".join(self.messages)
        for marker in markers:
            self.assertNotIn(marker, logged)
        arrival = next(e for e in reversed(self.state.entries) if e.get("signed") and e.get("token"))
        self.assertEqual(arrival["objectKey"], fixture.ORACLE_KEY.decode())
        self.assertTrue(arrival["range"] and arrival["ifMatch"] and arrival["ifUnmodifiedSince"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
