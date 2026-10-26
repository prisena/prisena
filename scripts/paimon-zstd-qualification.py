#!/usr/bin/env python3
"""Qualify an explicit macOS/arm64 debug static-Zstd archive, never select one by recency.

This produces a C-body/stack certificate under an explicit platform-runtime
assumption, plus actual guard/ASan evidence. It does not admit sources, fund Rust
containers, bind a Worker executable, or grant native Paimon/row authority.
"""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import platform
import re
import stat
import struct
import subprocess
import tarfile
import tempfile

SYS_CHECKSUM = "91e19ebc2adc8f83e43039e79776e3fda8ca919132d68a1fed6a5faca2683748"
WRAPPER_CHECKSUM = "84a6455c73fbc2382518c167cbcb4d67b8de98102045e7afa093e5e02b17d925"
COHORTS = {
    "native-minimal": {"features": {"experimental", "std"}, "legacy": False},
    "fixture-legacy": {"features": {"experimental", "legacy", "std", "zdict_builder"}, "legacy": True},
}
MACOS_VERSION = "27.0.1"
MACOS_BUILD = "26A434"
RUNTIME_IMAGES = {
    **{name: ("/usr/lib/system/libsystem_platform.dylib", "080e4444a0fb391397564e470015f32f")
       for name in ("memcpy", "memmove", "memset", "bzero")},
    **{name: ("/usr/lib/system/libsystem_c.dylib", "fba7b23eaa603a909aa4a7a2e0ad63ee")
       for name in ("__memcpy_chk", "__memset_chk")},
    "__chkstk_darwin": ("/usr/lib/system/libsystem_pthread.dylib", "5a1828c3cbc23b85bd07c8ed10021a41"),
}
ENTRY_NAMES = ("ZSTD_versionNumber", "ZSTD_estimateDCtxSize", "ZSTD_getFrameHeader",
               "ZSTD_isError", "ZSTD_getErrorCode", "ZSTD_findFrameCompressedSize",
               "ZSTD_initStaticDCtx", "ZSTD_decompressDCtx")
RUNTIME_LEAVES = {"___chkstk_darwin", "___memcpy_chk", "___memset_chk",
                  "___stack_chk_fail", "_bzero", "_memcpy", "_memmove", "_memset"}
# Source-bound path summaries. Fresh initStatic establishes no dictionary and
# single-DDict mode. Rust's ordinary-frame admission excludes every legacy
# branch. freeDDict(NULL) returns before reading/customFree; no allocator edge
# is simply discarded because it was absent from a test trace.
PRUNED = {
    "_ZSTD_freeDDict": "null-ddict-return",
    "_ZSTD_decompressMultiFrame": {"_ZSTD_decompressLegacy", "_ZSTD_findFrameCompressedSizeLegacy",
        "_ZSTD_getFrameContentSize", "_ZSTD_DDict_dictContent", "_ZSTD_DDict_dictSize",
        "_ZSTD_decompressBegin_usingDDict"},
    "_ZSTD_findFrameSizeInfo": {"_ZSTD_findFrameSizeInfoLegacy"},
    "_ZSTD_decompressBegin_usingDict": {"_ZSTD_decompress_insertDictionary"},
    "_ZSTD_decodeFrameHeader": {"_ZSTD_DCtx_selectFrameDDict"},
}
INDIRECT = {
    **{f"huf_decompress:_HUF_decompress4X{x}_usingDTable_internal":
       [f"huf_decompress:_HUF_decompress4X{x}_usingDTable_internal_default"] for x in (1, 2)},
    **{f"huf_decompress:_HUF_decompress4X{x}_usingDTable_internal_fast":
       [f"huf_decompress:_HUF_decompress4X{x}_usingDTable_internal_fast_c_loop"] for x in (1, 2)},
    "zstd_decompress_block:_ZSTD_decompressSequencesLong_default": ["external:___chkstk_darwin"],
}
FSE_CYCLE = {"entropy_common:_FSE_readNCount", "entropy_common:_FSE_readNCount_bmi2",
             "entropy_common:_FSE_readNCount_body_default"}


def need(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def regular(path, maximum=64 * 1024 * 1024):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as stream:
        state = os.fstat(stream.fileno())
        need(state.st_nlink == 1 and state.st_size <= maximum and (state.st_mode & 0o170000) == 0o100000,
             f"expected bounded single-link regular file: {path}")
        return stream.read()


def write(path, data):
    with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600), "wb") as stream:
        stream.write(data)


def save(path, value):
    write(path, (json.dumps(value, sort_keys=True, indent=2) + "\n").encode())


def command(argv, *, cwd=None, timeout=120, env=None):
    result = subprocess.run(argv, cwd=cwd, text=True, capture_output=True, timeout=timeout,
                            env=env, check=False)
    need(result.returncode == 0, f"command failed ({result.returncode}): {argv}\n{result.stderr[-4000:]}")
    return result.stdout


def ar_members(data):
    need(data.startswith(b"!<arch>\n"), "not a regular ar archive")
    result = {}; offset = 8
    while offset < len(data):
        header = data[offset:offset + 60]
        need(len(header) == 60 and header[58:] == b"`\n", "bad ar member header")
        length = int(header[48:58]); body = data[offset + 60:offset + 60 + length]
        need(len(body) == length, "truncated ar member")
        name = header[:16].decode().strip()
        if name.startswith("#1/"):
            count = int(name[3:]); name = body[:count].rstrip(b"\0").decode(); body = body[count:]
        else:
            name = name.removesuffix("/")
        need(name and name not in result and "/" not in name and name not in {".", ".."}, "unsafe/duplicate ar name")
        result[name] = body; offset += 60 + length + (length & 1)
    need(offset == len(data), "ar extent differs")
    return result


def macho(data):
    header = struct.unpack_from("<8I", data)
    need(header[0] == 0xFEEDFACF and header[1] == 0x100000C, "only arm64 Mach-O is qualified")
    sections = []; offset = 32; symtab = None; minimum = None
    for _ in range(header[4]):
        kind, length = struct.unpack_from("<II", data, offset)
        if kind == 0x19:
            count = struct.unpack_from("<I", data, offset + 64)[0]
            for i in range(count):
                values = struct.unpack_from("<16s16sQQ8I", data, offset + 72 + i * 80)
                sections.append({"name": values[0].rstrip(b"\0").decode(),
                    "segment": values[1].rstrip(b"\0").decode(), "address": values[2],
                    "size": values[3], "offset": values[4], "reloc_offset": values[6],
                    "relocations": values[7], "flags": values[8]})
        if kind == 2:
            symtab = struct.unpack_from("<4I", data, offset + 8)
        if kind == 0x32:
            platform_id, minimum, sdk, tools = struct.unpack_from("<4I", data, offset + 8)
            need(platform_id == 1, "only macOS build version is qualified")
        offset += length
    need(symtab is not None and minimum is not None, "missing object identity")
    symoff, nsyms, stroff, _ = symtab; symbols = []
    for i in range(nsyms):
        string, kind, section, desc, value = struct.unpack_from("<IBBHQ", data, symoff + i * 16)
        end = data.find(b"\0", stroff + string)
        symbols.append({"name": data[stroff + string:end].decode(), "type": kind,
                        "section": section, "value": value})
    return {"sections": sections, "symbols": symbols, "minimum": minimum}


def published_source(source, archive):
    body = regular(archive)
    need(sha(body) == SYS_CHECKSUM, "zstd-sys archive does not match locked registry identity")
    inventory = {}; original_bytes = {}
    with tarfile.open(fileobj=io.BytesIO(body)) as package:
        for entry in package:
            need(entry.isfile(), "unexpected non-file package entry")
            parts = PurePosixPath(entry.name).parts[1:]
            need(parts and ".." not in parts, "unsafe package member")
            name = "/".join(parts); need(name not in inventory, "duplicate package member")
            expected = package.extractfile(entry).read()
            original_bytes[name] = expected
            inventory[name] = {"bytes": len(expected), "sha256": sha(expected), "mode": entry.mode}
    need(len(inventory) == 122, "selected source inventory changed")
    # Cargo's current cache has the original 0644 file modes; no write-bit
    # normalization is silently permitted. Ancestor directories are derived
    # from the archive names because this crate stores no directory entries.
    expected_dirs = {str(parent) for name in inventory for parent in PurePosixPath(name).parents
                     if str(parent) != "."}
    root_state = source.lstat()
    need(stat.S_ISDIR(root_state.st_mode) and stat.S_IMODE(root_state.st_mode) == 0o755,
         "source root must be an ordinary 0755 directory")
    directories = {}; generated = {}; seen = set(); pending = [source]
    while pending:
        directory = pending.pop()
        with os.scandir(directory) as entries:
            for entry in entries:
                path = Path(entry.path); name = str(path.relative_to(source))
                state = entry.stat(follow_symlinks=False); mode = stat.S_IMODE(state.st_mode)
                if stat.S_ISDIR(state.st_mode):
                    need(name in expected_dirs and mode == 0o755,
                         f"unexpected source directory or mode: {name}")
                    directories[name] = {"mode": mode}; pending.append(path)
                else:
                    need(stat.S_ISREG(state.st_mode) and state.st_nlink == 1,
                         f"linked or special source entry refused: {name}")
                    if name in inventory:
                        need(mode == inventory[name]["mode"], f"source mode differs from publication: {name}")
                        inventory[name]["actual_mode"] = mode; seen.add(name)
                    else:
                        need(name in {".cargo-ok", ".cargo-checksum.json"} and mode == 0o644,
                             f"unexpected source file or marker mode: {name}")
                        marker = regular(path, 256 * 1024)
                        if name == ".cargo-ok":
                            need(marker == b'{"v":1}', "unreviewed Cargo cache completion marker")
                        else:
                            checksum = json.loads(marker)
                            need(type(checksum) is dict and set(checksum) == {"files", "package"}
                                 and checksum["package"] == SYS_CHECKSUM
                                 and type(checksum["files"]) is dict
                                 and checksum["files"] in ({}, {n: v["sha256"] for n, v in inventory.items()}),
                                 "unreviewed Cargo cache checksum marker")
                        generated[name] = {"mode": mode, "bytes": len(marker), "sha256": sha(marker)}
    need(seen == set(inventory) and set(directories) == expected_dirs,
         "on-disk source inventory differs from complete publication")
    # Shape/link checks precede source reads, including special entries and
    # linked ancestor directories. The repeated closing inventory refuses any
    # observed mutation during the full qualification. No source is executed.
    for name, expected in original_bytes.items():
        need(regular(source / name) == expected, f"source differs from publication: {name}")
    return {"files": inventory, "directories": directories, "cargo_generated_markers": generated}


def cargo_gate(args, artifact):
    library = json.loads(regular(args.fingerprint)); run = json.loads(regular(args.build_run))
    features = COHORTS[args.cohort]["features"]
    need(set(json.loads(library["features"])) == features, "unreviewed zstd-sys features for explicit cohort")
    run_hash_file = args.build_run.with_suffix("")
    run_hash = int.from_bytes(bytes.fromhex(regular(run_hash_file).decode()), "little")
    need(any(dep[1] == "build_script_build" and dep[3] == run_hash for dep in library["deps"]),
         "library fingerprint does not depend on the explicit build run")
    variables = {item["RerunIfEnvChanged"]["var"]: item["RerunIfEnvChanged"]["val"]
                 for item in run["local"] if "RerunIfEnvChanged" in item}
    need(variables and all(value is None for value in variables.values()), "unreviewed C/build environment")
    out = args.build_run.parent.parent.parent / "build" / args.build_run.parent.name / "output"
    text = regular(out).decode()
    searches = [line.split("=", 2)[-1] for line in text.splitlines() if line.startswith("cargo:rustc-link-search=native=")]
    need(any(Path(path).resolve() == args.artifact.parent.resolve() for path in searches), "Cargo output does not select this archive")
    need("cargo:rustc-link-lib=static=zstd" in text, "not bundled static zstd")
    expected_rlib = "libzstd_sys-" + args.fingerprint.parent.name.removeprefix("zstd-sys-") + ".rlib"
    need(args.rust_artifact.name == expected_rlib, "rlib path does not identify the explicit library fingerprint")
    rust = ar_members(regular(args.rust_artifact))
    for name, value in artifact.items():
        if name.endswith(".o"):
            need(rust.get(name) == value, f"Rust rlib does not carry selected C member: {name}")
    return {"features": sorted(features), "fingerprint_sha256": sha(regular(args.fingerprint)),
            "build_run_sha256": sha(regular(args.build_run)), "build_output_sha256": sha(regular(out)),
            "rust_rlib_sha256": sha(regular(args.rust_artifact)), "archive_bound_to_rlib": True,
            "build_environment": variables}


def compile_objects(source, members, output, flags):
    objects = {}; certificates = []
    files = [*sorted((source / "zstd/lib/common").glob("*.c")), *sorted((source / "zstd/lib/decompress").glob("*.c"))]
    for path in files:
        if "xxhash" in path.name:
            continue
        names = [name for name in members if name.endswith("-" + path.stem + ".o")]
        need(len(names) == 1, f"ambiguous C archive member: {path.name}")
        obj = output / (path.stem + ".o")
        argv = flags + ["-fstack-usage", "-c", str(path.relative_to(source)), "-o", str(obj)]
        command(argv, cwd=source)
        data = regular(obj); need(data == members[names[0]], f"whole object differs from Cargo artifact: {path.name}")
        objects[path.stem] = (obj, data)
        certificates.append({"source": str(path.relative_to(source)), "archive_member": names[0],
             "whole_object_sha256": sha(data), "stack_usage_sha256": sha(regular(obj.with_suffix(".su"))) if obj.with_suffix(".su").exists() else None,
             "whole_object_equal": True, "command": argv})
    asm = [value for name, value in members.items() if name.endswith("-huf_decompress_amd64.o")]
    need(len(asm) == 1 and all(s["size"] == 0 for s in macho(asm[0])["sections"] if s["name"] == "__text"),
         "unqualified executable assembly path")
    return objects, certificates


def callgraph(objects):
    nodes = {}; global_symbols = {}; object_functions = {}
    for stem, (path, data) in objects.items():
        info = macho(data); text = next(s for s in info["sections"] if s["name"] == "__text")
        usage = {}
        if path.with_suffix(".su").exists():
            for line in regular(path.with_suffix(".su")).decode().splitlines():
                where, size, kind = line.split("\t"); need(kind == "static", "dynamic native stack frame")
                usage["_" + where.rsplit(":", 1)[1]] = int(size)
        functions = {}
        for symbol in info["symbols"]:
            if symbol["name"] in usage and symbol["section"] and info["sections"][symbol["section"] - 1]["name"] == "__text":
                uid = stem + ":" + symbol["name"]; functions[symbol["value"]] = uid
                nodes[uid] = {"name": symbol["name"], "object": stem, "stack": usage[symbol["name"]], "calls": set(), "indirect_sites": [], "indirect_tail_sites": [], "stack_probe_sites": []}
                if symbol["type"] & 1:
                    global_symbols[symbol["name"]] = uid
        relocs = {}
        for index in range(text["relocations"]):
            address, packed = struct.unpack_from("<iI", data, text["reloc_offset"] + index * 8)
            if packed & (1 << 27):
                relocs[address] = (packed >> 28, info["symbols"][packed & 0xFFFFFF]["name"])
        starts = sorted(functions)
        for index, start in enumerate(starts):
            end = starts[index + 1] if index + 1 < len(starts) else text["address"] + text["size"]
            node = nodes[functions[start]]
            for address in range(start, end, 4):
                word = struct.unpack_from("<I", data, text["offset"] + address - text["address"])[0]
                if word & 0xFFFFFC1F == 0xD61F0000:
                    node["indirect_tail_sites"].append(hex(address))
                if word & 0xFFFFFC1F == 0xD63F0000:
                    before = (relocs.get(address - 8), relocs.get(address - 4))
                    if word == 0xD63F0200 and all(item and item[1] == "___chkstk_darwin" for item in before):
                        node["stack_probe_sites"].append(hex(address))
                        node["calls"].add("external:___chkstk_darwin")
                    else:
                        node["indirect_sites"].append(hex(address))
                if word & 0xFC000000 in (0x94000000, 0x14000000):
                    if address in relocs and relocs[address][0] == 2:
                        node["calls"].add(relocs[address][1]); continue
                    immediate = word & 0x3FFFFFF
                    if immediate & (1 << 25): immediate -= 1 << 26
                    target = address + immediate * 4
                    if target in functions and (target != start or word & 0xFC000000 == 0x94000000):
                        node["calls"].add(functions[target])
        object_functions[stem] = functions
    for uid, node in nodes.items():
        local = {nodes[value]["name"]: value for value in object_functions[node["object"]].values()}
        calls = {value if ":" in value else local.get(value, global_symbols.get(value, "external:" + value)) for value in node["calls"]}
        summary = PRUNED.get(node["name"], set())
        node["unpruned_calls"] = sorted(calls)
        node["calls"] = set() if summary == "null-ddict-return" else {value for value in calls if value.rsplit(":", 1)[-1] not in summary}
        if node["indirect_sites"] and uid in INDIRECT:
            node["calls"].update(INDIRECT[uid])
    roots = [global_symbols["_" + name] for name in ENTRY_NAMES]; seen = set(); external = set(); pending = roots[:]
    while pending:
        uid = pending.pop()
        if uid.startswith("external:"):
            external.add(uid[9:]); continue
        need(uid in nodes, f"unresolved internal call: {uid}")
        if uid in seen: continue
        need(not nodes[uid]["indirect_tail_sites"], f"unreviewed reachable indirect tail branch: {uid}")
        if nodes[uid]["indirect_sites"]:
            need(uid in INDIRECT and len(nodes[uid]["indirect_sites"]) == 1, f"unreviewed reachable indirect call: {uid}")
        seen.add(uid); pending.extend(nodes[uid]["calls"])
    need(external <= RUNTIME_LEAVES, f"unqualified external calls: {external - RUNTIME_LEAVES}")
    # Exactly one source-bounded cycle: hbSize<8 pads to eight bytes and calls
    # back once. A second recursion is impossible because sizeof(buffer)==8.
    colors = {}; cycles = []
    def visit(uid, path):
        if uid.startswith("external:"): return
        if colors.get(uid) == 1:
            cycle = set(path[path.index(uid):]); need(cycle == FSE_CYCLE, f"unreviewed native recursion: {cycle}")
            cycles.append(sorted(cycle)); return
        if colors.get(uid) == 2: return
        colors[uid] = 1
        for value in nodes[uid]["calls"]: visit(value, path + [uid])
        colors[uid] = 2
    for uid in roots: visit(uid, [])
    need(cycles, "expected source-bounded short-header FSE cycle disappeared")
    internal_bound = sum(nodes[uid]["stack"] for uid in seen) + sum(nodes[uid]["stack"] for uid in FSE_CYCLE)
    need(internal_bound <= 48 * 1024, "C-owned stack exceeds selected 48 KiB ceiling")
    serial = {uid: {**node, "calls": sorted(node["calls"])} for uid, node in nodes.items()}
    return {"roots": roots, "reachable": sorted(seen), "nodes": serial, "runtime_leaves": sorted(external),
            "bounded_recursion": {"functions": sorted(FSE_CYCLE), "maximum_activations": 2},
            "sum_source_bounded_frames_bytes": internal_bound, "c_stack_ceiling_bytes": 48 * 1024,
            "platform_runtime_headroom_bytes": 16 * 1024, "native_stack_reservation_bytes": 64 * 1024,
            "platform_headroom_is_explicit_runtime_assumption": True}


def ocf_payloads(repository, output):
    payloads = []; metadata_files = 0
    for root, tables in [(repository / "spikes/paimon-reintroduction/fixtures", ("append_only", "pk_mor", "pk_dv", "schema_evo")),
                         (repository / "test-data/paimon-standard-v1", ("append", "pk_mor", "pk_dv"))]:
        for table in tables:
            for path in sorted((root / table / "manifest").iterdir()):
                data = regular(path, 1024 * 1024); need(data[:4] == b"Obj\x01", "not OCF fixture metadata"); position = 4
                def number():
                    nonlocal position
                    value = shift = 0
                    for _ in range(10):
                        need(position < len(data), "truncated fixture varint"); byte = data[position]; position += 1
                        value |= (byte & 127) << shift
                        if byte < 128: return (value >> 1) ^ -(value & 1)
                        shift += 7
                    raise ValueError("oversized fixture varint")
                def blob():
                    nonlocal position
                    size = number(); need(0 <= size <= len(data) - position, "bad fixture bytes extent")
                    result = data[position:position + size]; position += size; return result
                metadata = {}
                while True:
                    count = number()
                    if count == 0: break
                    if count < 0: count = -count; number()
                    need(count <= 64, "fixture metadata map too large")
                    for _ in range(count):
                        key = blob(); metadata[key] = blob()
                need(metadata.get(b"avro.codec") == b"zstandard", "unexpected fixture codec")
                sync = data[position:position + 16]; position += 16
                while position < len(data):
                    count = number(); size = number(); need(count >= 0 and 0 <= size <= len(data) - position - 16, "bad fixture block")
                    value = data[position:position + size]; position += size
                    need(data[position:position + 16] == sync, "fixture sync differs"); position += 16
                    dest = output / f"payload-{len(payloads):03}.zst"; write(dest, value); payloads.append(dest)
                metadata_files += 1
    need((metadata_files, len(payloads)) == (94, 87), "current/reference fixture cohort differs")
    return payloads


GUARD_SOURCE = r'''
#define ZSTD_STATIC_LINKING_ONLY
#include "zstd.h"
#include <dlfcn.h>
#include <mach-o/loader.h>
#include <stdalign.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
static alignas(8) unsigned char arena[128*1024];
static unsigned char scratch[1024*1024], generated[1024*1024], plain[1024*1024+1];
static size_t calls, successes, refusals, native_errors, unknowns;
typedef struct {unsigned char *mapping, *data; size_t mapping_size, usable, size;} Guard;
static void fail(const char *s) {fprintf(stderr,"%s\n",s);exit(20);}
static Guard buffer(size_t size, int right) {
 size_t page=(size_t)sysconf(_SC_PAGESIZE), usable=((size?size:1)+page-1)/page*page;
 unsigned char *p=mmap(NULL,usable+2*page,PROT_NONE,MAP_PRIVATE|MAP_ANON,-1,0);
 if(p==MAP_FAILED || mprotect(p+page,usable,PROT_READ|PROT_WRITE)) fail("guard mmap");
 memset(p+page,0xa5,usable); Guard g={p,p+page+(right?usable-size:0),usable+2*page,usable,size};return g;
}
static void release(Guard g) {munmap(g.mapping,g.mapping_size);}
static void canary(Guard g) {
 size_t page=(size_t)sysconf(_SC_PAGESIZE); unsigned char *begin=g.mapping+page,*end=begin+g.usable;
 for(unsigned char *p=begin;p<g.data;++p) if(*p!=0xa5)fail("left extent overwrite");
 for(unsigned char *p=g.data+g.size;p<end;++p) if(*p!=0xa5)fail("right extent overwrite");
}
static int decode(const void *src,size_t size,void *dst,size_t capacity,void *ws,size_t wsz,size_t *written) {
 ZSTD_FrameHeader h={0};size_t r=ZSTD_getFrameHeader(&h,src,size),pos,n=0;
 if(ZSTD_isError(r)||r||h.frameType!=ZSTD_frame||h.dictID||h.windowSize>8*1024*1024ULL)return 1;
 if(h.frameContentSize!=ZSTD_CONTENTSIZE_UNKNOWN&&h.frameContentSize>capacity)return 1;
 size_t tail=h.checksumFlag?4:0;if(size<tail)return 1;size_t end=size-tail;pos=h.headerSize;
 for(;;) {
  if(pos>end||end-pos<3)return 1;const unsigned char *p=(const unsigned char*)src+pos;
  unsigned v=p[0]|(p[1]<<8)|(p[2]<<16),kind=(v>>1)&3;pos+=3;
  if(++n>256||kind==3)return 1;size_t bytes=kind==1?1:v>>3;
  if(bytes>end-pos)return 1;pos+=bytes;if(v&1){if(pos!=end)return 1;break;}
 }
 r=ZSTD_findFrameCompressedSize(src,size);if(ZSTD_isError(r)||r!=size)return 1;
 ZSTD_DCtx *d=ZSTD_initStaticDCtx(ws,wsz);if(!d)fail("static context refused");
 ++calls;r=ZSTD_decompressDCtx(d,dst,capacity,src,size);
 if(ZSTD_isError(r)){++native_errors;return 2;}if(r>capacity)fail("native result extent");
 ++successes;unknowns+=h.frameContentSize==ZSTD_CONTENTSIZE_UNKNOWN;*written=r;return 0;
}
static void exercise(const unsigned char *src,size_t size,int expected) {
 size_t actual=0;int baseline=decode(src,size,scratch,sizeof(scratch),arena,sizeof(arena),&actual);
 if(expected>=0&&baseline!=expected)fail("unexpected case result");
 for(int side=0;side<2;++side){
  size_t cap=baseline==0?actual:sizeof(scratch),written=0,context=ZSTD_estimateDCtxSize();
  Guard input=buffer(size,side),output=buffer(cap,!side),workspace=buffer(context,side);
  memcpy(input.data,src,size);size_t page=(size_t)sysconf(_SC_PAGESIZE);
  if(mprotect(input.mapping+page,input.usable,PROT_READ))fail("read-only source");
  int result=decode(input.data,size,output.data,cap,workspace.data,context,&written);
  if(result!=baseline||(result==0&&written!=actual))fail("guarded result differs");
  canary(output);canary(workspace);release(input);release(output);release(workspace);
  if(result)++refusals;
 }
}
static void runtime_stamp(void){
 const char *names[]={"memcpy","memmove","memset","bzero","__memcpy_chk","__memset_chk","__chkstk_darwin"};
 printf("\"runtimeImages\":[");
 for(size_t i=0;i<sizeof(names)/sizeof(names[0]);++i){
  void *p=dlsym(RTLD_DEFAULT,names[i]);Dl_info d;if(!p||!dladdr(p,&d))fail("unresolved runtime leaf");
  const struct mach_header_64 *h=d.dli_fbase;const unsigned char *c=(const unsigned char*)(h+1);const unsigned char *uuid=NULL;
  if(h->magic!=MH_MAGIC_64||h->ncmds>1024)fail("runtime image header");
  for(uint32_t j=0;j<h->ncmds;++j){const struct load_command *l=(const void*)c;if(l->cmd==LC_UUID)uuid=c+8;c+=l->cmdsize;}
  if(!uuid)fail("runtime image UUID");
  printf("%s{\"symbol\":\"%s\",\"image\":\"%s\",\"uuid\":\"",i?",":"",names[i],d.dli_fname);
  for(int j=0;j<16;++j)printf("%02x",uuid[j]);printf("\"}");
 }printf("]");
}
int main(int argc,char **argv){
 if(ZSTD_versionNumber()!=10507||ZSTD_estimateDCtxSize()>sizeof(arena))fail("runtime cohort");
 unsigned char first[65536];size_t first_size=0;
 for(int i=1;i<argc;++i){FILE *f=fopen(argv[i],"rb");if(!f)fail("payload open");size_t size=fread(generated,1,sizeof(generated),f);if(fgetc(f)!=EOF)fail("payload size");fclose(f);exercise(generated,size,0);if(!first_size){first_size=size;memcpy(first,generated,size);}}
 if(!first_size)fail("empty corpus");
 memcpy(generated,first,first_size);generated[first_size]=0;exercise(generated,first_size+1,1);
 memcpy(generated+first_size,first,first_size);exercise(generated,first_size*2,1);exercise(first,first_size-1,1);
 uint32_t state=0x12345678;for(int i=0;i<2048;++i){memcpy(generated,first,first_size);state=state*1664525+1013904223;size_t at=state%first_size;generated[at]^=(unsigned char)(1+(state>>24));exercise(generated,first_size,-1);}
 ZSTD_CCtx *c=ZSTD_createCCtx();if(!c)fail("test compressor");
 if(ZSTD_isError(ZSTD_CCtx_setParameter(c,ZSTD_c_contentSizeFlag,0)))fail("test parameter");
 memset(plain,'x',sizeof(plain));size_t size=ZSTD_compress2(c,generated,sizeof(generated),plain,sizeof(plain));if(ZSTD_isError(size))fail("test compression");exercise(generated,size,2);ZSTD_freeCCtx(c);
 c=ZSTD_createCCtx();if(!c)fail("raw dictionary compressor");state=0x3456789;
 for(int i=0;i<8192;++i){state=state*1664525+1013904223;plain[i]=(unsigned char)(state>>24);}
 if(ZSTD_isError(ZSTD_CCtx_loadDictionary(c,plain,8192)))fail("raw dictionary load");
 size=ZSTD_compress2(c,generated,sizeof(generated),plain+7168,1024);if(ZSTD_isError(size)||ZSTD_getDictID_fromFrame(generated,size))fail("raw dictionary frame");exercise(generated,size,2);ZSTD_freeCCtx(c);
 size_t empty=ZSTD_compress(generated,sizeof(generated),"",0,1);if(ZSTD_isError(empty))fail("empty compression");size_t header=ZSTD_frameHeaderSize(generated,empty);
 for(int blocks=256;blocks<=257;++blocks){for(int i=0;i<blocks;++i){generated[header+3*i]=(i+1==blocks);generated[header+3*i+1]=generated[header+3*i+2]=0;}exercise(generated,header+3*blocks,blocks==256?0:1);}
 printf("{\"version\":%u,\"contextBytes\":%zu,\"nativeCalls\":%zu,\"successes\":%zu,\"guardedRefusals\":%zu,\"nativeErrors\":%zu,\"unknownFcsSuccesses\":%zu,",ZSTD_versionNumber(),ZSTD_estimateDCtxSize(),calls,successes,refusals,native_errors,unknowns);runtime_stamp();printf("}\n");return 0;
}
'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cohort", choices=tuple(COHORTS), required=True,
                        help="explicit audited feature/C-flag profile; no default or automatic inference")
    for name in ("artifact", "rust-artifact", "fingerprint", "build-run", "source-root", "registry-archive"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--output-parent", type=Path, default=Path("/tmp"))
    args = parser.parse_args(); script = Path(__file__).resolve(); repository = script.parents[1]
    script_identity = sha(regular(script))
    need(platform.system() == "Darwin" and platform.machine() == "arm64", "only Darwin arm64 is qualified")
    bad = [name for name in os.environ if name.startswith("DYLD_") or name in {"CPATH", "C_INCLUDE_PATH", "CPLUS_INCLUDE_PATH", "LIBRARY_PATH", "SDKROOT", "CFLAGS", "CPPFLAGS", "LDFLAGS", "CC", "MACOSX_DEPLOYMENT_TARGET", "ZSTD_SYS_USE_PKG_CONFIG"}]
    need(not bad, f"unreviewed live build/runtime environment: {bad}")
    macos = command(["sw_vers"])
    need(command(["sw_vers", "-productVersion"]).strip() == MACOS_VERSION
         and command(["sw_vers", "-buildVersion"]).strip() == MACOS_BUILD,
         "unreviewed macOS runtime cohort")
    need(not args.source_root.is_symlink(), "linked source root refused")
    args.artifact = args.artifact.resolve(); args.rust_artifact = args.rust_artifact.resolve(); args.source_root = args.source_root.resolve()
    parent = args.output_parent.resolve(); need(not parent.is_relative_to(repository), "output must be outside repository")
    parent.mkdir(parents=True, exist_ok=True); output = Path(tempfile.mkdtemp(prefix="prisena-paimon-zstd-qualification-", dir=parent)); print(output, flush=True)
    source = published_source(args.source_root, args.registry_archive)
    wrapper = repository / "crates/prisena-paimon/src/zstd.rs"
    need(sha(regular(wrapper)) == WRAPPER_CHECKSUM, "codec profile source changed; re-review state summaries")
    artifact_bytes = regular(args.artifact); members = ar_members(artifact_bytes); cargo = cargo_gate(args, members)
    selected = next(value for name, value in members.items() if name.endswith("-zstd_decompress.o")); minimum = macho(selected)["minimum"]
    need(minimum == 27 << 16, "only actual macOS 27.0 C deployment profile is qualified")
    sdk = command(["xcrun", "--show-sdk-path"]).strip(); compiler = command(["xcrun", "--find", "clang"]).strip()
    compiler_version = command([compiler, "--version"]); need("clang-2100.3.34.2" in compiler_version, "unreviewed C compiler")
    legacy = COHORTS[args.cohort]["legacy"]
    flags = [compiler, "-O0", "-ffunction-sections", "-fdata-sections", "-fPIC", "-g", "-gdwarf-2", "-fno-omit-frame-pointer", "-arch", "arm64", "-mmacosx-version-min=27.0", "-isysroot", sdk, "-I", "zstd/lib/", "-I", "zstd/lib/common"]
    if legacy:
        flags += ["-I", "zstd/lib/legacy"]
    flags += ["-w", "-DZSTD_LIB_DEPRECATED=0", "-fmerge-all-constants", "-fvisibility=hidden", "-DXXH_PRIVATE_API", "-DZSTDLIB_VISIBILITY="]
    if legacy:
        flags += ["-DZDICTLIB_VISIBILITY="]
    flags += ["-DZSTDERRORLIB_VISIBILITY="]
    if legacy:
        flags += ["-DZSTD_LEGACY_SUPPORT=1"]
    # The untouched build.rs emits no legacy define/include or dictionary-
    # builder visibility define for native-minimal. The published C source
    # consequently defines ZSTD_LEGACY_SUPPORT=0; require that actual macro.
    objects, certificates = compile_objects(args.source_root, members, output, flags)
    macros = command(flags + ["-dM", "-E", "zstd/lib/decompress/huf_decompress.c"], cwd=args.source_root)
    required = {"DYNAMIC_BMI2": "0", "ZSTD_ENABLE_ASM_X86_64_BMI2": "0", "ZSTD_TRACE": "ZSTD_HAVE_WEAK_SYMBOLS", "ZSTD_HAVE_WEAK_SYMBOLS": "0", "DEBUGLEVEL": "0"}
    definitions = dict(re.findall(r"^#define (\w+) (.+)$", macros, re.M))
    need(all(definitions.get(key) == value for key, value in required.items()), "unreviewed CPU/debug/tracing macro cohort")
    need("FUZZING_BUILD_MODE_UNSAFE_FOR_PRODUCTION" not in definitions, "unsafe fuzzing build")
    legacy_macros = command(flags + ["-dM", "-E", "zstd/lib/decompress/zstd_decompress.c"], cwd=args.source_root)
    legacy_definitions = dict(re.findall(r"^#define (\w+) (.+)$", legacy_macros, re.M))
    need(legacy_definitions.get("ZSTD_LEGACY_SUPPORT") == ("1" if legacy else "0"),
         "unreviewed decompressor legacy macro")
    required["ZSTD_LEGACY_SUPPORT"] = "1" if legacy else "0"
    graph = callgraph(objects); save(output / "callgraph.json", graph); save(output / "objects.json", certificates)
    payloads = ocf_payloads(repository, output); guard = output / "guard.c"; write(guard, GUARD_SOURCE.encode())
    executable = output / "guard"; command([compiler, "-std=c11", "-O0", "-isysroot", sdk, "-arch", "arm64", "-mmacosx-version-min=27.0", "-I" + str(args.source_root / "zstd/lib"), str(guard), str(args.artifact), "-o", str(executable)])
    guard_result = json.loads(command([str(executable), *map(str, payloads)], timeout=120))
    images = {item["symbol"]: (item["image"], item["uuid"]) for item in guard_result["runtimeImages"]}
    need(images == RUNTIME_IMAGES, "unreviewed runtime image/UUID/interposition")
    asan = output / "asan"; asan.mkdir(); asan_objects = []
    for item in certificates:
        obj = asan / Path(item["source"]).with_suffix(".o").name
        command(flags + ["-fsanitize=address", "-c", item["source"], "-o", str(obj)], cwd=args.source_root)
        asan_objects.append(str(obj))
    asan_executable = output / "guard-asan"
    command([compiler, "-std=c11", "-O0", "-fsanitize=address", "-isysroot", sdk, "-arch", "arm64", "-mmacosx-version-min=27.0", "-I" + str(args.source_root / "zstd/lib"), str(guard), *asan_objects, str(args.artifact), "-o", str(asan_executable)])
    env = os.environ.copy(); env["ASAN_OPTIONS"] = "detect_leaks=0:abort_on_error=1"
    asan_result = json.loads(command([str(asan_executable), *map(str, payloads)], timeout=120, env=env))
    need(sha(regular(args.artifact)) == sha(artifact_bytes) and sha(regular(wrapper)) == WRAPPER_CHECKSUM
         and sha(regular(script)) == script_identity and published_source(args.source_root, args.registry_archive) == source,
         "source/artifact/script changed during qualification")
    evidence = {path.name: {"bytes": path.stat().st_size, "sha256": sha(regular(path))}
                for path in (script, guard, executable, asan_executable, output / "callgraph.json", output / "objects.json")}
    evidence["asan_objects"] = {Path(path).name: sha(regular(Path(path))) for path in asan_objects}
    report = {"scope": "C codec qualification under the explicit pinned-platform runtime assumption; no source/P-W/Worker/native or row adoption",
      "output": str(output), "cohort": args.cohort, "status": "passed-scoped-C-body-stack-and-guard-gates", "source_archive_sha256": SYS_CHECKSUM,
      "source_files": source["files"], "source_directories": source["directories"], "cargo_generated_markers": source["cargo_generated_markers"],
      "wrapper_sha256": WRAPPER_CHECKSUM, "artifact_sha256": sha(artifact_bytes), "cargo": cargo,
      "compiler": compiler_version, "compiler_flags": flags, "macos": macos, "macros": required,
      "macro_sources": {"CPU_debug_tracing": "zstd/lib/decompress/huf_decompress.c", "ZSTD_LEGACY_SUPPORT": "zstd/lib/decompress/zstd_decompress.c"},
      "evidence": evidence, "input_paths": {name: str(getattr(args, name)) for name in ("artifact", "rust_artifact", "fingerprint", "build_run", "source_root", "registry_archive")},
      "object_rebuild_count": len(certificates), "whole_objects_identical_including_stack_usage_build": True,
      "stack": {key: value for key, value in graph.items() if key not in {"nodes", "reachable"}},
      "work_domain": {"stored_bytes_per_frame": 1048576, "output_bytes_per_frame": 1048576, "internal_blocks_per_frame": 256,
        "sequence_iterations_per_block": 65535 + 0x7F00, "sequence_table_cells_per_block": 512 + 512 + 256,
        "huffman_table_cells_per_block": 4096, "literal_bytes_per_block": 131072,
        "scalar_machine_instruction_or_wallclock_quote": False, "capture_wide_decoded_ceiling_required": 16777216},
      "native_arena_ceiling_bytes": 131072, "guard_actual_archive": guard_result, "asan_recompiled_same_source": asan_result,
      "runtime_assumption": "Standard non-interposed libSystem byte-copy/fill and compiler stack-probe/guard intrinsics obey their ABI, allocate no task-owned buffers, and fit the separately reserved 16 KiB leaf headroom. The C-owned bound is source/object-derived; this runtime allowance is explicit, not established by malloc tracing or ASan. Fatal corruption-only stack-check paths are outside valid native executions.",
      "remaining_accepting_gates": ["bind this exact rlib/archive/features/flags certificate to the actual Worker compiler-artifact closure", "original Open source/output/arena/Rust container/error/alias payments and final release", "capture-wide source/member/decoded/work ceilings before constructors", "actual confined/native metadata workflow; no data or rows follow"]}
    save(output / "report.json", report); print(json.dumps({"status": report["status"], "report": str(output / "report.json"), "context": guard_result["contextBytes"], "C_stack_sum": graph["sum_source_bounded_frames_bytes"], "native_stack_reservation": graph["native_stack_reservation_bytes"], "guard_native_calls": guard_result["nativeCalls"]}, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, struct.error, subprocess.SubprocessError) as error:
        raise SystemExit(f"Zstandard qualification refused: {error}") from error
