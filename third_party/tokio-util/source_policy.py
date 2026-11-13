#!/usr/bin/env python3
from pathlib import Path
import hashlib,json,tarfile,stat,difflib
ROOT=Path(__file__).resolve().parent
ARCHIVE_SHA="494815d09bf52b5548659851081238f0ca39ff638363907596da739561c62c52"
PATCHED = ('Cargo.toml', 'src/sync/cancellation_token.rs', 'src/sync/mod.rs', 'src/sync/mpsc.rs', 'src/sync/native_cancellation.rs', 'src/sync/reusable_box.rs')
def sha(data):return hashlib.sha256(data).hexdigest()
def originals():
 result={}
 with tarfile.open(ROOT/"upstream/tokio-util-0.7.19.crate")as archive:
  for entry in archive.getmembers():
   if entry.isdir():continue
   assert entry.isfile() and not entry.issym() and not entry.islnk()
   result["/".join(entry.name.split("/")[1:])]=(entry.mode,archive.extractfile(entry).read())
 return result
def exact_delta(original):
 return "".join(line for path in PATCHED for line in difflib.unified_diff(original.get(path,(0,b""))[1].decode().splitlines(keepends=True),(ROOT/path).read_text().splitlines(keepends=True),fromfile="a/"+path if path in original else "/dev/null",tofile="b/"+path))
def maintained():
 return{str(p.relative_to(ROOT)):{"mode":oct(stat.S_IMODE(p.stat().st_mode)),"bytes":p.stat().st_size,"sha256":sha(p.read_bytes())}for p in sorted(ROOT.rglob("*"))if p.is_file()and"target"not in p.relative_to(ROOT).parts and"__pycache__"not in p.relative_to(ROOT).parts and str(p.relative_to(ROOT))!="source-inventory.json"}
