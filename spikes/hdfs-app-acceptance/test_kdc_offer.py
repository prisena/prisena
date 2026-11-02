#!/usr/bin/env python3
"""Offline tests of the real credential-free kdc_probe over a fake socket.

Run: python3 -I -B spikes/hdfs-app-acceptance/test_kdc_offer.py
No Docker, network, keytab, vault or fixture state is used.
"""
import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location('hdfs_acceptance_offer_tests',
                                            Path(__file__).with_name('acceptance.py'))
acceptance = importlib.util.module_from_spec(spec)
spec.loader.exec_module(acceptance)

SENTINEL = b'offline-nonsecret-cookie-and-salt-not-for-output'


def pa(kind, payload):
    return acceptance.der_seq(acceptance.ctx(1, acceptance.der_int(kind)),
                              acceptance.ctx(2, acceptance.der(4, payload)))


def enctype_info(enctypes, salt_tag=0x1B):
    return acceptance.der_seq(*[
        acceptance.der_seq(acceptance.ctx(0, acceptance.der_int(enctype)),
                           acceptance.ctx(1, acceptance.der(salt_tag, SENTINEL)))
        for enctype in enctypes])


def krb_error(methods=None, code=25):
    fields = [acceptance.ctx(0, acceptance.der_int(5)),
              acceptance.ctx(1, acceptance.der_int(30)),
              acceptance.ctx(4, acceptance.der(0x18, b'20261102000000Z')),
              acceptance.ctx(5, acceptance.der_int(0)),
              acceptance.ctx(6, acceptance.der_int(code)),
              acceptance.ctx(9, acceptance.der_string('PRISENA.TEST')),
              acceptance.ctx(10, acceptance.principal_name(2, ['krbtgt', 'PRISENA.TEST']))]
    if methods is not None:
        fields.append(acceptance.ctx(12, acceptance.der(4, acceptance.der_seq(*methods))))
    return acceptance.der(0x7E, acceptance.der_seq(*fields))


class FakeSocket:
    def __init__(self, packet):
        self.packet = packet
        self.offset = 0
        self.requests = []
        self.reads = []
        self.closed = False

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.closed = True

    def sendall(self, request):
        self.requests.append(request)

    def recv(self, size, _flags=0):
        self.reads.append(size)
        value = self.packet[self.offset:self.offset + size]
        self.offset += len(value)
        return value


class KdcOfferTests(unittest.TestCase):
    def assert_credential_free_request(self, stream):
        self.assertEqual(len(stream.requests), 1)
        request = stream.requests[0]
        self.assertEqual(int.from_bytes(request[:4], 'big'), len(request) - 4)
        tag, content, end = acceptance.der_read(request, 4)
        self.assertEqual((tag, end), (0x6A, len(request)))
        outer = dict(acceptance.der_children(acceptance.der_children(content)[0][1]))
        self.assertNotIn(0xA3, outer, 'AS-REQ must contain no preauthentication data')
        body = dict(acceptance.der_children(acceptance.der_children(outer[0xA4])[0][1]))
        requested = acceptance.der_children(acceptance.der_children(body[0xA8])[0][1])
        self.assertEqual(requested, [(2, b'\x14')], 'only enctype 20 may be requested')
        self.assertTrue(stream.closed)

    def probe(self, methods=None, code=25):
        reply = krb_error(methods, code)
        stream = FakeSocket(len(reply).to_bytes(4, 'big') + reply)
        with patch.object(acceptance.socket, 'create_connection', return_value=stream) as connect:
            result = acceptance.kdc_probe(acceptance.KDC_PORT, 'alice')
        connect.assert_called_once_with(('127.0.0.1', 18088), timeout=5)
        self.assert_credential_free_request(stream)
        self.assertNotIn(SENTINEL.decode(), json.dumps(result))
        self.assertEqual(result['errorCode'], code)
        self.assertEqual(result['preauthRequired'], code == 25)
        self.assertEqual(result['clientPrincipalUnknown'], code == 6)
        self.assertIsInstance(result['skewSeconds'], (float, int))
        self.assertIsInstance(result['roundTripMillis'], (float, int))
        return result

    def test_missing_info2_with_method_data_is_null(self):
        # The observed MIT reply when the fixture principal has no enctype 20:
        # FAST and a cookie, with neither ETYPE-INFO nor ETYPE-INFO2 present.
        result = self.probe([pa(136, b''), pa(133, SENTINEL)])
        self.assertIsNone(result['etypeInfo2Enctypes'])
        self.assertEqual(result['padataTypes'], [136, 133])
        self.assertFalse(result['etypeInfoPresent'])
        self.assertFalse(result['etypeInfo2Present'])
        self.assertIsNone(result['etypeInfoEnctypes'])

    def test_no_method_data_preserves_unknown_principal_summary(self):
        result = self.probe(code=6)
        self.assertEqual(result['padataTypes'], [])
        self.assertFalse(result['etypeInfoPresent'])
        self.assertFalse(result['etypeInfo2Present'])
        self.assertIsNone(result['etypeInfoEnctypes'])
        self.assertIsNone(result['etypeInfo2Enctypes'])

    def test_empty_method_data_does_not_claim_an_empty_info2(self):
        result = self.probe([])
        self.assertEqual(result['padataTypes'], [])
        self.assertFalse(result['etypeInfo2Present'])
        self.assertIsNone(result['etypeInfo2Enctypes'])

    def test_explicit_empty_info2_remains_an_empty_array(self):
        result = self.probe([pa(19, enctype_info([]))])
        self.assertEqual(result['padataTypes'], [19])
        self.assertTrue(result['etypeInfo2Present'])
        self.assertEqual(result['etypeInfo2Enctypes'], [])

    def test_normal_info2_reports_20_without_emitting_salt_or_cookie(self):
        result = self.probe([pa(136, b''), pa(19, enctype_info([20])),
                             pa(2, b''), pa(133, SENTINEL)])
        self.assertEqual(result['padataTypes'], [136, 19, 2, 133])
        self.assertTrue(result['etypeInfo2Present'])
        self.assertEqual(result['etypeInfo2Enctypes'], [20])
        self.assertFalse(result['etypeInfoPresent'])
        self.assertIsNone(result['etypeInfoEnctypes'])

    def test_legacy_info_is_reported_separately_and_never_changes_requested_type(self):
        result = self.probe([pa(11, enctype_info([18], salt_tag=4))])
        self.assertEqual(result['padataTypes'], [11])
        self.assertTrue(result['etypeInfoPresent'])
        self.assertEqual(result['etypeInfoEnctypes'], [18])
        self.assertFalse(result['etypeInfo2Present'])
        self.assertIsNone(result['etypeInfo2Enctypes'])

    def test_each_info_type_retains_its_own_offers(self):
        result = self.probe([pa(11, enctype_info([18], salt_tag=4)), pa(19, enctype_info([20]))])
        self.assertEqual(result['etypeInfoEnctypes'], [18])
        self.assertEqual(result['etypeInfo2Enctypes'], [20])

    def test_reply_size_is_refused_before_reading_an_oversized_body(self):
        for size in [0, 65537]:
            with self.subTest(size=size):
                stream = FakeSocket(size.to_bytes(4, 'big'))
                with patch.object(acceptance.socket, 'create_connection', return_value=stream):
                    with self.assertRaises(acceptance.HostError):
                        acceptance.kdc_probe(acceptance.KDC_PORT, 'alice')
                self.assertEqual(stream.reads, [4])
                self.assert_credential_free_request(stream)


if __name__ == '__main__':
    unittest.main()
