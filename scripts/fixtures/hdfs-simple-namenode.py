#!/usr/bin/env python3
"""A local SIMPLE NameNode script for the Storage Browser and Check smoke."""

import argparse
import asyncio
import itertools
import json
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
})
FILES = {f"{path}/{name}" for path, names in DIRECTORIES.items() for name in names if name.endswith(".parquet")}
CONTROL_EXCEPTION = b"org.apache.hadoop.security.AccessControlException"


def entry(path, name=""):
    directory = path in DIRECTORIES
    return b"".join([
        number(1, 1 if directory else 2),
        blob(2, name.encode()),
        number(3, 0 if directory else 4096),
        blob(4, number(1, 0o755 if directory else 0o644)),
        blob(5, b"reader"),
        blob(6, b"readers"),
        number(7, 1_700_000_000_000),
        number(8, 1_700_000_000_000),
        number(13, zlib.crc32(path.encode()) + 1),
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


async def serve(reader, writer, socket_id, hold_seconds, retry):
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

            if method == "getFileInfo":
                body = blob(1, entry(path)) if path in DIRECTORIES or path in FILES else b""
            elif method == "getListing":
                after = request[2].decode()
                if path == "/browse/replaced":
                    # A file replaced the directory between stat and list.
                    prefix = blob(1, entry("/browse/dir-01/part.parquet"))
                else:
                    prefix = b"".join(blob(1, entry(f"{path}/{name}", name)) for name in DIRECTORIES[path] if name > after)
                body = blob(1, prefix + number(2, 0))
            elif method == "getServerDefaults":
                body = blob(1, b"".join(number(tag, value) for tag, value in enumerate([128 << 20, 512, 65536, 1, 4096], 1)))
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


async def main(options):
    socket_ids = itertools.count(1)
    retry = set()

    async def accept(reader, writer):
        await serve(reader, writer, next(socket_ids), options.hold_seconds, retry)

    server = await asyncio.start_server(accept, "127.0.0.1", options.port)
    log("ready", port=server.sockets[0].getsockname()[1])
    async with server:
        await server.serve_forever()


if __name__ == "__main__":
    arguments = argparse.ArgumentParser(description=__doc__)
    arguments.add_argument("--port", type=int, default=0)
    arguments.add_argument("--hold-seconds", type=float, default=4)
    asyncio.run(main(arguments.parse_args()))
