#!/usr/bin/env python3
"""A local SIMPLE NameNode script for the Storage Browser and Check smoke."""

import argparse
import asyncio
import itertools
import json
import os
from pathlib import Path
import stat
import struct
import zlib


def varint(value):
    output = bytearray()
    while value >= 128:
        output.append((value & 127) | 128)
        value >>= 7
    output.append(value)
    return bytes(output)


def number(tag, value):
    return varint(tag << 3) + varint(value)


def length_prefixed(data):
    return varint(len(data)) + data


def blob(tag, data):
    return varint((tag << 3) | 2) + length_prefixed(data)


def read_varint(data, offset):
    value = 0
    for shift in range(0, 64, 7):
        byte = data[offset]
        offset += 1
        value |= (byte & 127) << shift
        if byte < 128:
            return value, offset
    raise ValueError("invalid varint")


def read_blob(data, offset):
    length, offset = read_varint(data, offset)
    end = offset + length
    if end > len(data):
        raise ValueError("incomplete blob")
    return data[offset:end], end


def fields(data):
    result = {}
    offset = 0
    while offset < len(data):
        tag, offset = read_varint(data, offset)
        kind = tag & 7
        if kind == 0:
            value, offset = read_varint(data, offset)
        elif kind == 2:
            value, offset = read_blob(data, offset)
        else:
            raise ValueError("unexpected field kind")
        result[tag >> 3] = value
    return result


def log(event, **details):
    print(json.dumps({"event": event, **details}), flush=True)


DIRECTORIES = {f"/browse/dir-{index:02}": [] for index in range(1, 21)}
DIRECTORIES.update({
    "/browse": ["denied", *[path.rsplit("/", 1)[1] for path in DIRECTORIES], "hold", "replaced", "retry"],
    "/browse/denied": [],
    "/browse/hold": ["held.parquet"],
    "/browse/replaced": [],
    "/browse/retry": ["recovered.parquet"],
    "/browse/dir-01": ["nested", "part.parquet"],
    "/browse/dir-01/nested": ["events.parquet"],
    "/full-batch": [f"item-{index:03}.parquet" for index in range(500)],
})
FILES = {f"{path}/{name}" for path, names in DIRECTORIES.items() for name in names if name.endswith(".parquet")}
CONTROL_EXCEPTION = b"org.apache.hadoop.security.AccessControlException"
BLOCK_SIZE = 128 << 20
CHECKSUM_STRIDE = 512
PARQUET_DIRECTORY = "/browse/dir-01/nested"
PARQUET_ALIASES = ["extensionless", " padded.parquet "]
PARQUET_FILES = FILES | {f"{PARQUET_DIRECTORY}/{name}" for name in PARQUET_ALIASES}


class ParquetFixture:
    def __init__(self, path):
        self.path = path
        self.port = None

    def status(self):
        try:
            observed = self.path.stat()
        except FileNotFoundError:
            return None
        if not stat.S_ISREG(observed.st_mode) or not 0 < observed.st_size <= BLOCK_SIZE:
            raise ValueError("expected a Parquet fixture in one replicated block")
        return observed

    def locations(self, path, observed):
        device = blob(1, b"127.0.0.1") + blob(2, b"localhost") + blob(3, b"fixture-dn")
        device += number(4, self.port) + number(5, 0) + number(6, 0)
        block = blob(1, b"pool-fixture") + number(2, block_id(path))
        block += number(3, observed.st_mtime_ns) + number(4, observed.st_size)
        location = blob(1, block) + number(2, 0) + blob(3, blob(1, device)) + number(4, 0)
        # LocatedBlockProto requires the field even for a token-free SIMPLE reply.
        location += blob(5, b"\x0a\x00\x12\x00\x1a\x00\x22\x00")
        return number(1, observed.st_size) + blob(2, location) + number(3, 0) + number(5, 1)


def block_id(path):
    return zlib.crc32(path.encode()) + 1


def entry(path, name="", observed=None, locations=None):
    directory = path in DIRECTORIES
    length = 0 if directory else 4096 if observed is None else observed.st_size
    modified = 1_700_000_000_000 if observed is None else observed.st_mtime_ns // 1_000_000
    identity = path if observed is None else f"{observed.st_ino}:{path}"
    return b"".join([
        number(1, 1 if directory else 2),
        blob(2, name.encode()),
        number(3, length),
        blob(4, number(1, 0o755 if directory else 0o644)),
        blob(5, b"reader"),
        blob(6, b"readers"),
        number(7, modified),
        number(8, modified),
        number(13, zlib.crc32(identity.encode()) + 1),
        b"" if locations is None else number(10, 1) + number(11, BLOCK_SIZE) + blob(12, locations),
    ])


async def frame(reader):
    length, = struct.unpack(">I", await reader.readexactly(4))
    if length > 16 * 1024:
        raise ValueError("fixture request too large")
    return await reader.readexactly(length)


async def send(writer, header, body=None):
    payload = length_prefixed(header)
    if body is not None:
        payload += length_prefixed(body)
    writer.write(struct.pack(">I", len(payload)) + payload)
    await writer.drain()


async def serve(reader, writer, socket_id, hold_seconds, retry, parquet):
    try:
        if await reader.readexactly(7) != b"hrpc\x09\x00\x00":
            raise ValueError("expected SIMPLE IPC preamble")
        context = await frame(reader)
        rpc, offset = read_blob(context, 0)
        user_context, _ = read_blob(context, offset)
        client = fields(rpc)[4]
        user = fields(fields(user_context)[2])[1].decode()
        log("connection", socket=socket_id, user=user)
        while True:
            call = await frame(reader)
            rpc, offset = read_blob(call, 0)
            method, offset = read_blob(call, offset)
            request, _ = read_blob(call, offset)
            rpc = fields(rpc)
            if rpc[4] != client:
                raise ValueError("client identity changed")
            call_id = rpc[3] // 2
            method = fields(method)[1].decode()
            request = fields(request)
            path = request.get(1, b"").decode()
            log("request", socket=socket_id, method=method, path=path)

            if user == "mismatch":
                header = number(1, (1 << 32) - 1) + number(2, 2) + blob(4, CONTROL_EXCEPTION)
                header += blob(5, b"SIMPLE authentication is not enabled. Available:[TOKEN, KERBEROS]")
                await send(writer, header + number(6, 15))
                return
            if method == "getListing" and path == "/browse/denied":
                await send(writer, number(1, call_id) + number(2, 1) + blob(4, CONTROL_EXCEPTION) + blob(7, client))
                return
            if method == "getListing" and path == "/browse/hold":
                try:
                    if await asyncio.wait_for(reader.read(1), timeout=hold_seconds) == b"":
                        log("canceled", socket=socket_id, path=path)
                        return
                    raise ValueError("unexpected request while a reply is held")
                except asyncio.TimeoutError:
                    pass
            if method == "getListing" and path == "/browse/retry" and not retry:
                retry.add(path)
                log("retry", socket=socket_id, path=path)
                return

            observed_file = parquet.status() if parquet is not None else None
            if method == "getFileInfo":
                is_file = path in FILES if parquet is None else path in PARQUET_FILES and observed_file is not None
                observed = observed_file if is_file else None
                body = blob(1, entry(path, observed=observed)) if path in DIRECTORIES or is_file else b""
            elif method == "getLocatedFileInfo":
                if path in PARQUET_FILES and observed_file is not None:
                    locations = parquet.locations(path, observed_file)
                    body = blob(1, entry(path, observed=observed_file, locations=locations))
                else:
                    body = b""
            elif method == "getListing":
                after = request[2].decode()
                if path == "/browse/replaced":
                    # A file replaced the directory between stat and list.
                    prefix = blob(1, entry("/browse/dir-01/part.parquet"))
                else:
                    names = DIRECTORIES[path]
                    if parquet is not None and path == PARQUET_DIRECTORY:
                        names = sorted([*names, *PARQUET_ALIASES])
                    prefix = b""
                    for name in names:
                        full = f"{path}/{name}"
                        if name <= after or (parquet is not None and full in PARQUET_FILES and observed_file is None):
                            continue
                        observed = observed_file if full in PARQUET_FILES else None
                        prefix += blob(1, entry(full, name, observed))
                body = blob(1, prefix + number(2, 0))
            elif method == "getServerDefaults":
                values = [BLOCK_SIZE, CHECKSUM_STRIDE, 65536, 1, 4096]
                body = blob(1, b"".join(number(tag, value) for tag, value in enumerate(values, 1)))
            else:
                raise ValueError(f"unexpected method {method}")
            await send(writer, number(1, call_id) + number(2, 0) + blob(7, client), body)
            log("reply", socket=socket_id, method=method, path=path)
    except (asyncio.IncompleteReadError, ConnectionError):
        pass
    finally:
        writer.close()
        await writer.wait_closed()
        log("closed", socket=socket_id)


async def read_length_prefixed(reader):
    count = 0
    for shift in range(0, 21, 7):
        byte, = await reader.readexactly(1)
        count |= (byte & 127) << shift
        if byte < 128:
            if count > 8192:
                raise ValueError("DataNode request too large")
            return await reader.readexactly(count)
    raise ValueError("DataNode frame length too large")


def packet(offset, sequence, data, terminal):
    checksums = [zlib.crc32(data[index:index + CHECKSUM_STRIDE]) for index in range(0, len(data), CHECKSUM_STRIDE)]
    header = b"\x09" + struct.pack("<Q", offset) + b"\x11" + struct.pack("<Q", sequence)
    header += number(3, int(terminal)) + b"\x25" + struct.pack("<I", len(data))
    length = 4 + 4 * len(checksums) + len(data)
    return struct.pack(">IH", length, len(header)) + header + b"".join(struct.pack(">I", crc) for crc in checksums) + data


async def read_block(reader, writer, parquet, delay):
    try:
        if await reader.readexactly(3) != b"\x00\x1c\x51":
            raise ValueError("expected stock OP_READ_BLOCK")
        request = fields(await read_length_prefixed(reader))
        block = fields(fields(fields(request[1])[1])[1])
        offset, length = request[2], request[3]
        log("read", block=block[2], offset=offset, length=length)
        if delay:
            try:
                if await asyncio.wait_for(reader.read(1), timeout=delay) == b"":
                    log("readCanceled", block=block[2])
                    return
                raise ValueError("unexpected data before Block response")
            except asyncio.TimeoutError:
                pass
        try:
            source = parquet.path.open("rb")
        except FileNotFoundError:
            writer.write(length_prefixed(number(1, 1)))
            await writer.drain()
            return
        with source:
            observed = os.fstat(source.fileno())
            if block[1] != b"pool-fixture" or block[2] not in {block_id(path) for path in PARQUET_FILES} \
                    or block[3] != observed.st_mtime_ns or block[4] != observed.st_size:
                writer.write(length_prefixed(number(1, 1)))
                await writer.drain()
                return
            if offset + length > observed.st_size:
                raise ValueError("range out of bounds")
            start = offset // CHECKSUM_STRIDE * CHECKSUM_STRIDE
            end = min(observed.st_size, (offset + length + CHECKSUM_STRIDE - 1) // CHECKSUM_STRIDE * CHECKSUM_STRIDE)
            source.seek(start)
            checksum_info = blob(1, number(1, 1) + number(2, CHECKSUM_STRIDE)) + number(2, start)
            writer.write(length_prefixed(number(1, 0) + blob(4, checksum_info)))
            sequence = 0
            for position in range(start, end, 64 * 1024):
                data = source.read(min(64 * 1024, end - position))
                writer.write(packet(position, sequence, data, False))
                await writer.drain()
                sequence += 1
            writer.write(packet(end, sequence, b"", True))
            await writer.drain()
        if fields(await read_length_prefixed(reader)) != {1: 6}:
            raise ValueError("expected CHECKSUM_OK")
        log("readFinished", block=block[2], offset=offset, length=length)
    except (asyncio.IncompleteReadError, ConnectionError):
        log("readClosed")
    finally:
        writer.close()
        await writer.wait_closed()


async def main(options):
    socket_ids = itertools.count(1)
    retry = set()
    parquet = ParquetFixture(options.parquet) if options.parquet is not None else None

    async def accept(reader, writer):
        await serve(reader, writer, next(socket_ids), options.hold_seconds, retry, parquet)

    async def data_node(reader, writer):
        await read_block(reader, writer, parquet, options.read_delay)

    data_server = None
    if parquet is not None:
        data_server = await asyncio.start_server(data_node, "127.0.0.1", 0)
        parquet.port = data_server.sockets[0].getsockname()[1]

    server = await asyncio.start_server(accept, "127.0.0.1", options.port)
    log("ready", port=server.sockets[0].getsockname()[1], dataNodePort=parquet.port if parquet else None)
    try:
        async with server:
            await server.serve_forever()
    finally:
        if data_server is not None:
            data_server.close()
            await data_server.wait_closed()


if __name__ == "__main__":
    arguments = argparse.ArgumentParser(description=__doc__)
    arguments.add_argument("--port", type=int, default=0)
    arguments.add_argument("--hold-seconds", type=float, default=4)
    arguments.add_argument("--parquet", type=Path)
    arguments.add_argument("--read-delay", type=float, default=0)
    asyncio.run(main(arguments.parse_args()))
