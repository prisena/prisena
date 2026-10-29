"""Hostile SFTP v3 subsystem for client-bound tests (sshd ForceCommand).

The behaviour is selected by the authenticated account ($USER):
  evilbig     READDIR reply declares a 512 MiB NAME packet, streams 256 MiB of
              it, then stalls for 25 s and exits.
  evilcount   READDIR reply is a 77-byte NAME packet claiming 0xFFFFFFF0 names.
  evilhandle  OPENDIR returns the non-UTF-8 handle bytes ff fe 80 00; READDIR
              answers only if the exact bytes come back.
  evilorder   With two READDIRs in flight, answers the second with EOF before
              the first with names (out-of-order completion).
  evilskew    Holds the first READDIR and answers every later one at once
              (10 names each); releases the first only after 1 s without a
              new request; after 20 name replies answers EOF. A client that
              lets overtaking replies free read-ahead slots keeps sending.
  evilstderr  On the first READDIR writes 64 MiB to stderr (SSH extended
              data) and never answers.
Only stdin/stdout/stderr of this process are used; it never touches /data.
"""

import os
import select
import struct
import sys
import time

USER = os.environ.get("USER", "")
OUT = sys.stdout.buffer


def read_exact(n):
    buf = b""
    while len(buf) < n:
        chunk = os.read(0, n - len(buf))
        if not chunk:
            sys.exit(0)
        buf += chunk
    return buf


def read_packet():
    (length,) = struct.unpack(">I", read_exact(4))
    if length > (1 << 20):
        sys.exit(1)
    body = read_exact(length)
    return body[0], body[1:]


def send(kind, payload):
    OUT.write(struct.pack(">IB", len(payload) + 1, kind) + payload)
    OUT.flush()


def sstr(b):
    return struct.pack(">I", len(b)) + b


def status(rid, code):
    send(101, struct.pack(">II", rid, code) + sstr(b"") + sstr(b""))


def handle(rid, h):
    send(102, struct.pack(">I", rid) + sstr(h))


def names(rid, ns):
    entries = b"".join(sstr(n) + sstr(n) + struct.pack(">IQ", 1, 7) for n in ns)
    send(104, struct.pack(">II", rid, len(ns)) + entries)


def readable(timeout):
    r, _, _ = select.select([0], [], [], timeout)
    return bool(r)


def write_all(fd, data):
    while data:
        data = data[os.write(fd, data):]


HANDLE = b"\xff\xfe\x80\x00" if USER == "evilhandle" else b"\x00\x00\x00\x01"

read_packet()  # INIT
send(2, struct.pack(">I", 3))  # VERSION 3, no extensions

held = []
readdirs = 0
skew_first = None
skew_replies = 0


def skew_names(rid):
    global skew_replies
    skew_replies += 1
    names(rid, [b"s%02d-%d" % (skew_replies, i) for i in range(10)])


while True:
    if skew_first is not None and not readable(1.0):
        # No new request for a second: release the held first READDIR.
        skew_names(skew_first)
        skew_first = None
        continue
    if held and not readable(0.3):
        # A client with a single READDIR in flight: answer in order.
        rid = held.pop(0)
        if readdirs <= 1:
            names(rid, [b"x1", b"x2", b"x3"])
        else:
            status(rid, 1)
        continue
    kind, body = read_packet()
    (rid,) = struct.unpack(">I", body[:4])
    if kind == 11:  # OPENDIR
        handle(rid, HANDLE)
    elif kind == 12:  # READDIR
        readdirs += 1
        (hlen,) = struct.unpack(">I", body[4:8])
        raw = body[8 : 8 + hlen]
        if USER == "evilbig":
            OUT.write(struct.pack(">IBI", 512 << 20, 104, rid))
            chunk = b"\0" * (1 << 20)
            for _ in range(256):
                OUT.write(chunk)
            OUT.flush()
            time.sleep(25)
            sys.exit(0)
        elif USER == "evilcount":
            send(104, struct.pack(">II", rid, 0xFFFFFFF0) + b"\0" * 64)
        elif USER == "evilhandle":
            if raw != HANDLE:
                status(rid, 4)  # FAILURE: the client did not return the exact bytes
            elif readdirs == 1:
                names(rid, [b"ok-1", b"ok-2"])
            else:
                status(rid, 1)
        elif USER == "evilorder":
            held.append(rid)
            if len(held) == 2:
                first, second = held
                held.clear()
                status(second, 1)  # EOF for the later request first
                names(first, [b"x1", b"x2", b"x3"])
                readdirs = 2
        elif USER == "evilskew":
            if readdirs == 1:
                skew_first = rid  # held: every later request overtakes it
            elif skew_replies < 20:
                skew_names(rid)
            else:
                status(rid, 1)
        elif USER == "evilstderr":
            chunk = b"e" * (64 << 10)
            try:
                for _ in range(1024):  # 64 MiB of SSH extended data
                    write_all(2, chunk)
            except OSError:
                sys.exit(0)
            time.sleep(30)
            sys.exit(0)
        else:
            status(rid, 1)
    elif kind == 4:  # CLOSE
        status(rid, 0)
    elif kind in (7, 17):  # LSTAT / STAT
        send(105, struct.pack(">III", rid, 4, 0o40755))
    elif kind == 16:  # REALPATH
        names(rid, [b"/x"])
    else:
        status(rid, 8)  # OP_UNSUPPORTED
