"""Source-only bounded helper for one excluded overlap fixture.

The final controllers must admit these exact bytes before installing this own
module as overlap_codec. No entry point, subprocess or credential operation.
"""
import hashlib
import json
import re
import stat


class Refusal(Exception):
    pass


def check(condition, fixed_code):
    if not condition:
        raise Refusal(fixed_code)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def read_file(path, maximum, mode=None):
    for parent in path.parents:
        check(not parent.is_symlink(), 'input-parent-symlink')
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and not path.is_symlink()
          and before.st_size <= maximum, 'bounded-regular-file-required')
    if mode is not None:
        check(stat.S_IMODE(before.st_mode) == mode, 'file-mode-differs')
    with path.open('rb') as stream:
        raw = stream.read(maximum + 1)
    after = path.lstat()
    identity = lambda item: (item.st_dev, item.st_ino, item.st_mode,
                             item.st_size, item.st_mtime_ns, item.st_ctime_ns)
    check(len(raw) == before.st_size and identity(before) == identity(after),
          'file-changed-during-read')
    return raw, {'sha256': sha(raw), 'bytes': len(raw),
                 'mode': oct(stat.S_IMODE(before.st_mode))}


def unique(pairs):
    result = {}
    for key, value in pairs:
        check(key not in result, 'duplicate-json-field')
        result[key] = value
    return result


def decoded(raw):
    return json.loads(raw, object_pairs_hook=unique)


def fields(value, required, optional=()):
    check(isinstance(value, dict) and set(required) <= set(value)
          and set(value) <= set(required) | set(optional), 'fixed-fields-required')


def integer(value, minimum=0, maximum=2147483647):
    check(type(value) is int and minimum <= value <= maximum, 'bounded-integer-required')


def boolean(value):
    check(type(value) is bool, 'boolean-required')


def identifier(value, maximum=128):
    check(isinstance(value, str) and len(value) <= maximum
          and re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$-]*', value) is not None,
          'bounded-identifier-required')


def file_fact(value, maximum=1048576, mode=None):
    fields(value, ('sha256', 'bytes', 'mode'))
    check(isinstance(value['sha256'], str)
          and re.fullmatch('[0-9a-f]{64}', value['sha256']) is not None, 'file-sha-required')
    integer(value['bytes'], 0, maximum)
    check(value['mode'] in ('0o600', '0o644', '0o755')
          and (mode is None or value['mode'] == mode), 'file-mode-differs')


def bounded_tree(value, depth=0, budget=None):
    if budget is None:
        budget = [32768]
    budget[0] -= 1
    check(budget[0] >= 0 and depth <= 12, 'bounded-metadata-required')
    if isinstance(value, dict):
        check(len(value) <= 512, 'metadata-map-bound')
        for key, child in value.items():
            check(isinstance(key, str) and 0 < len(key) <= 1024
                  and all(ord(c) >= 32 and ord(c) != 127 for c in key), 'metadata-key-bound')
            bounded_tree(child, depth + 1, budget)
    elif isinstance(value, list):
        check(len(value) <= 512, 'metadata-list-bound')
        for child in value:
            bounded_tree(child, depth + 1, budget)
    elif isinstance(value, str):
        check(len(value.encode('utf-8')) <= 4096
              and all(ord(c) >= 32 and ord(c) != 127 for c in value), 'metadata-text-bound')
    else:
        check(value is None or type(value) is bool
              or type(value) is int and -(2 ** 63) <= value < 2 ** 63,
              'metadata-primitive-required')
