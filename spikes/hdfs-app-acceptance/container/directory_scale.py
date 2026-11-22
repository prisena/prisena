#!/usr/bin/env python3
"""Seed a disposable Hadoop image and start an unmodified SIMPLE NameNode."""

from collections import Counter
import json
from pathlib import Path
import re
import signal
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fixture import CONF, HADOOP, LOGS, READY, STATE, check, environment, hdfs, wait_listening, xml


SIZES = (10_000, 100_000, 1_000_000)
AUDIT = LOGS / "audit.log"


def configure(port, page_size):
    CONF.mkdir()
    LOGS.mkdir()
    (CONF / "core-site.xml").write_text(xml({
        "fs.defaultFS": f"hdfs://127.0.0.1:{port}",
        "hadoop.security.authentication": "simple",
    }))
    (CONF / "hdfs-site.xml").write_text(xml({
        "dfs.namenode.rpc-address": f"127.0.0.1:{port}",
        "dfs.namenode.rpc-bind-host": "0.0.0.0",
        "dfs.namenode.name.dir": "file:///state/namenode",
        "dfs.namenode.http-address": "127.0.0.1:0",
        "dfs.namenode.safemode.extension": 0,
        "dfs.webhdfs.enabled": "false",
        "dfs.ls.limit": page_size,
    }))
    (CONF / "log4j.properties").write_text(f"""\
log4j.rootLogger=WARN,console
log4j.appender.console=org.apache.log4j.ConsoleAppender
log4j.appender.console.layout=org.apache.log4j.SimpleLayout
log4j.logger.org.apache.hadoop.hdfs.server.namenode.FSNamesystem.audit=INFO,audit
log4j.additivity.org.apache.hadoop.hdfs.server.namenode.FSNamesystem.audit=false
log4j.appender.audit=org.apache.log4j.FileAppender
log4j.appender.audit.File={AUDIT}
log4j.appender.audit.layout=org.apache.log4j.PatternLayout
log4j.appender.audit.layout.ConversionPattern=%m%n
""")


def inode(identity, name):
    return (f"<inode><id>{identity}</id><type>DIRECTORY</type><name>{name}</name>"
            "<mtime>0</mtime><permission>root:supergroup:0755</permission>"
            "<nsquota>-1</nsquota><dsquota>-1</dsquota></inode>\n")


def seed():
    hdfs("namenode", "-format", "-nonInteractive")
    image = STATE / "namenode/current/fsimage_0000000000000000000"
    blank = STATE / "blank.xml"
    expanded = STATE / "expanded.xml"
    hdfs("oiv", "-p", "XML", "-i", str(image), "-o", str(blank))
    root_id = 16_385
    first_parent = root_id + 1
    first_child = first_parent + len(SIZES)
    blank_xml = blank.read_text()
    check(f"<lastInodeId>{root_id}</lastInodeId><numInodes>1</numInodes>" in blank_xml
          and "<INodeDirectorySection></INodeDirectorySection>" in blank_xml,
          "the stock formatted FSImage XML shape changed")
    head, remainder = blank_xml.split("</INodeSection>", 1)
    middle, tail = remainder.split("<INodeDirectorySection></INodeDirectorySection>", 1)
    head = head.replace(f"<lastInodeId>{root_id}</lastInodeId><numInodes>1</numInodes>",
                        f"<lastInodeId>{first_child + sum(SIZES) - 1}</lastInodeId>"
                        f"<numInodes>{1 + len(SIZES) + sum(SIZES)}</numInodes>")
    with expanded.open("w") as output:
        output.write(head)
        output.writelines(inode(first_parent + i, f"size-{size}") for i, size in enumerate(SIZES))
        child = first_child
        for size in SIZES:
            output.writelines(inode(child + i, f"item-{i:07}") for i in range(size))
            child += size
        output.write("</INodeSection>" + middle + "<INodeDirectorySection>")
        output.write(f"<directory><parent>{root_id}</parent>")
        output.writelines(f"<child>{first_parent + i}</child>" for i in range(len(SIZES)))
        output.write("</directory>\n")
        child = first_child
        for i, size in enumerate(SIZES):
            output.write(f"<directory><parent>{first_parent + i}</parent>")
            output.writelines(f"<child>{child + j}</child>" for j in range(size))
            output.write("</directory>\n")
            child += size
        output.write("</INodeDirectorySection>" + tail)
    hdfs("oiv", "-p", "ReverseXML", "-i", str(expanded), "-o", str(image), timeout=120)
    expanded.unlink()
    blank.unlink()


def serve(port, page_size):
    configure(port, page_size)
    seed()
    with (LOGS / "namenode.log").open("wb") as log:
        process = subprocess.Popen([str(HADOOP / "hdfs"), "namenode"],
            env={**environment(), "HADOOP_HEAPSIZE_MAX": "2048m"},
            stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT)
    try:
        wait_listening(process, port)
        hdfs("dfsadmin", "-safemode", "wait")
        output = hdfs("dfs", "-count", *(f"/size-{size}" for size in SIZES)).stdout.decode()
        actual = {name: (int(dirs), int(files)) for dirs, files, _, name in
                  (line.split() for line in output.splitlines())}
        check(actual == {f"/size-{size}": (size + 1, 0) for size in SIZES},
              f"stock NameNode counted different fixture directories: {actual}")
        marker = READY.with_suffix(".tmp")
        marker.write_text(json.dumps({"directoryEntries": list(SIZES), "listingBatch": page_size}))
        marker.replace(READY)
        raise RuntimeError(f"stock NameNode exited with {process.wait()}")
    except Exception:
        print((LOGS / "namenode.log").read_text(errors="replace")[-5000:], file=sys.stderr)
        raise
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=15)


def counts():
    requests = Counter()
    for line in AUDIT.read_text().splitlines():
        match = re.search(r"\bcmd=(getfileinfo|listStatus)\tsrc=/size-([0-9]+)\t", line)
        if match:
            requests[f"{match[2]}:{match[1]}"] += 1
    print(json.dumps(requests))


def interrupted(*_):
    raise SystemExit(0)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, interrupted)
    if sys.argv[1:] == ["counts"]:
        counts()
    else:
        serve(int(sys.argv[1]), int(sys.argv[2]))
