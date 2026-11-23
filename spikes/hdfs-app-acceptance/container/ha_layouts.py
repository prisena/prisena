"""Seed and verify real striped and encryption-zone files in the owned HA fixture."""

import hashlib
from pathlib import Path
import subprocess
import tempfile

if __package__:
    from . import fixture
else:
    import fixture

KEY_PROVIDER = "jceks://file/state/ha-layout-samples.jceks"
KEY_NAME = "prisena-layout-oracle"
EC_POLICY = "XOR-2-1-1024k"
STRIPED = f"{fixture.ROOT}/erasure-coded/oracle.parquet"
ENCRYPTED = f"{fixture.ROOT}/encryption-zone/oracle.parquet"
LIVE_STRIPED = f"{fixture.ROOT}/live-erasure-coded.parquet"
LIVE_ENCRYPTED = f"{fixture.ROOT}/live-encryption-zone/oracle.parquet"


def put_oracle(path, *, striped=False):
    options = ("-Ddfs.blocksize=1048576",) if striped else ()
    fixture.hdfs("dfs", *options, "-put", str(fixture.ORACLE), path)


def create_key():
    result = subprocess.run(
        [str(fixture.HADOOP / "hadoop"), "key", "create", KEY_NAME, "-provider", KEY_PROVIDER],
        env=fixture.environment(), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, timeout=30,
    )
    fixture.check(result.returncode == 0, "stock Hadoop could not create the disposable zone key")


def seed():
    fixture.hdfs("dfs", "-mkdir", "-p", str(Path(STRIPED).parent), str(Path(ENCRYPTED).parent),
                 str(Path(LIVE_ENCRYPTED).parent))
    fixture.hdfs("ec", "-enablePolicy", "-policy", EC_POLICY)
    fixture.hdfs("ec", "-setPolicy", "-path", str(Path(STRIPED).parent), "-policy", EC_POLICY)
    fixture.hdfs("crypto", "-createZone", "-path", str(Path(ENCRYPTED).parent), "-keyName", KEY_NAME)
    put_oracle(STRIPED, striped=True)
    for path in (ENCRYPTED, LIVE_STRIPED, LIVE_ENCRYPTED):
        put_oracle(path)
    return verify((STRIPED,), (ENCRYPTED,))


def replace_live():
    staging = str(Path(STRIPED).parent / "replacement.parquet")
    put_oracle(staging, striped=True)
    fixture.hdfs("dfs", "-rm", "-skipTrash", LIVE_STRIPED, LIVE_ENCRYPTED)
    fixture.hdfs("dfs", "-mv", staging, LIVE_STRIPED)
    fixture.hdfs("crypto", "-createZone", "-path", str(Path(LIVE_ENCRYPTED).parent), "-keyName", KEY_NAME)
    put_oracle(LIVE_ENCRYPTED)
    return {"replaced": [LIVE_STRIPED, LIVE_ENCRYPTED]}


def verify(striped, encrypted):
    for path in striped:
        output = fixture.hdfs("ec", "-getPolicy", "-path", path, user="reader").stdout
        fixture.check(EC_POLICY.encode() in output, f"stock Hadoop did not report the erasure coding policy for {path}")
    zones = fixture.hdfs("crypto", "-listZones").stdout
    for path in encrypted:
        directory = str(Path(path).parent)
        fixture.check(any(line.split() == [directory.encode(), KEY_NAME.encode()] for line in zones.splitlines()),
                      f"stock Hadoop did not report the encryption zone for {path}")
        # Treat the stock client's encryption information as private fixture
        # input. Keep only the fact that a file has the expected zone protocol.
        info = fixture.hdfs("crypto", "-getFileEncryptionInfo", "-path", path).stdout
        fixture.check(b"Encryption zones" in info and KEY_NAME.encode() in info,
                      f"stock Hadoop did not report file encryption information for {path}")
    with tempfile.TemporaryDirectory(prefix="ha-unsupported-oracle-", dir=fixture.STATE) as directory:
        for number, path in enumerate((*striped, *encrypted)):
            local = Path(directory) / f"{number}.parquet"
            fixture.hdfs("dfs", "-get", path, str(local), user="reader")
            fixture.check(hashlib.sha256(local.read_bytes()).hexdigest() == fixture.ORACLE_SHA,
                          f"stock Hadoop read a different Parquet oracle from {path}")
    return {"erasureCoded": list(striped), "encryptionZone": list(encrypted),
            "counts": {"erasureCoded": len(striped), "encryptionZone": len(encrypted)},
            "ecPolicy": EC_POLICY, "oracleSha256": fixture.ORACLE_SHA}
