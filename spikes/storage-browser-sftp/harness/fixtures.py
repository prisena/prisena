"""Generate the /data fixture tree inside the container (run as `browse`).

/data is a tmpfs, so 1,000,000 empty files are created in seconds and vanish
with the container. Prints one JSON summary, including the exact 4000-byte
directory path used for the PATH_MAX truncation case.
"""

import json
import os

D = "/data"


def touch(path, data=b"", dir_fd=None):
    fd = os.open(path, os.O_CREAT | os.O_WRONLY | os.O_TRUNC, 0o644, dir_fd=dir_fd)
    if data:
        os.write(fd, data)
    os.close(fd)


def part_name(i):
    return f"part-{i:07d}-{(i * 2654435761) & 0xFFFFFFFF:08x}.parquet"


def bulk(path, n):
    os.makedirs(path)
    dfd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        for i in range(n):
            touch(part_name(i), dir_fd=dfd)
    finally:
        os.close(dfd)


summary = {}

# Small mixed directory.
small = f"{D}/small"
os.makedirs(f"{small}/sub")
for name in ["a.parquet", "b c.parquet", "café-nfc.parquet", "café-nfd.parquet", ".hidden"]:
    touch(os.path.join(small, name), b"x")
os.symlink("sub", f"{small}/link-to-sub")
os.symlink("nope", f"{small}/dangling")
summary["small"] = len(os.listdir(small))

# WP14 passive-layout fixtures: real directories, symlink and raw spelling.
for name in ("_delta_log", "metadata", "schema", ".hoodie"):
    os.makedirs(f"{D}/t/{name}")
os.makedirs(f"{D}/s")
os.symlink("../t/_delta_log", f"{D}/s/_delta_log")
os.makedirs(f"{D}/u/_DELTA_LOG")
os.makedirs(f"{D}/f")
touch(f"{D}/f/_delta_log", b"not a directory")
summary["layout"] = {"t": 4, "s": "symlink", "u": "uppercase", "f": "file"}

# Raw, non-UTF-8 names; \xff and \xfe collide under lossy UTF-8 decoding.
nu = f"{D}/nonutf8".encode()
os.makedirs(nu)
for raw in [b"\xff", b"\xfe", b"caf\xe9.parquet", b"ok.parquet"]:
    touch(nu + b"/" + raw)
summary["nonutf8"] = len(os.listdir(nu))

# Lookup cases for NO_SUCH_FILE ambiguity.
lk = f"{D}/lookup"
os.makedirs(lk)
touch(f"{lk}/regular.txt", b"hello")
os.symlink("loop", f"{lk}/loop")

# Readable but not searchable: readdir(3) lists names, lstat(2) fails.
ne = f"{D}/noexec"
os.makedirs(ne)
for i in range(50):
    touch(f"{ne}/f{i:02d}")
os.chmod(ne, 0o444)
summary["noexec"] = 50

# A directory whose path is exactly 4000 bytes. sftp-server joins
# dir + "/" + name into a PATH_MAX (4096) buffer with snprintf, so names longer
# than 94 bytes are truncated before lstat(2).
deep = f"{D}/deep"
while 4000 - len(deep) > 251:
    deep += "/" + "d" * 250
deep += "/" + "d" * (4000 - len(deep) - 1)
assert len(deep) == 4000, len(deep)
os.makedirs(deep)
dfd = os.open(deep, os.O_RDONLY | os.O_DIRECTORY)
try:
    for name in ["s1", "s2", "s3"]:
        touch(name, b"short", dir_fd=dfd)
    alias = "A" * 94
    touch(alias, b"7 bytes", dir_fd=dfd)  # fits exactly: 4000 + 1 + 94 = 4095
    touch(alias + "-long-name-" + "a" * (200 - 94 - 11), dir_fd=dfd)  # truncates to `alias`
    touch("B" * 200, dir_fd=dfd)  # truncates to a name that does not exist
    summary["deepEntries"] = len(os.listdir(dfd))
finally:
    os.close(dfd)
summary["deepPath"] = deep
summary["deepPathBytes"] = len(deep.encode())

# Large file for the read channel.
with open(f"{D}/big.bin", "wb") as f:
    for _ in range(64):
        f.write(os.urandom(1 << 20))
summary["bigBinBytes"] = os.path.getsize(f"{D}/big.bin")

bulk(f"{D}/d100k", 100_000)
bulk(f"{D}/d1m", 1_000_000)
summary["d100k"] = 100_000
summary["d1m"] = 1_000_000
summary["nameExample"] = part_name(123)

print(json.dumps(summary))
