#!/usr/bin/env python3
from pathlib import Path
import hashlib,json,tarfile,stat,difflib
ROOT=Path(__file__).resolve().parent
ARCHIVE_SHA="202caea871b69668250d242070849eb495be178ed697a3e98aebce5bc81a0bed"
PATCHED = ('Cargo.toml', 'src/lib.rs', 'src/native_current_funding.rs', 'src/runtime/blocking/mod.rs', 'src/runtime/blocking/native.rs', 'src/runtime/blocking/native/thread.rs', 'src/runtime/blocking/native/tls.rs', 'src/runtime/blocking/pool.rs', 'src/runtime/blocking/shutdown.rs', 'src/runtime/builder.rs', 'src/runtime/context.rs', 'src/runtime/handle.rs', 'src/runtime/metrics/runtime.rs', 'src/runtime/mod.rs', 'src/runtime/park.rs', 'src/runtime/park/native.rs', 'src/runtime/scheduler/current_thread/mod.rs', 'src/runtime/scheduler/multi_thread/handle.rs', 'src/runtime/scheduler/multi_thread/mod.rs', 'src/runtime/scheduler/multi_thread/worker.rs', 'src/runtime/task/core.rs', 'src/runtime/task/harness.rs', 'src/runtime/task/list.rs', 'src/runtime/task/mod.rs', 'src/runtime/task/raw.rs', 'src/sync/batch_semaphore.rs', 'src/sync/mpsc/block.rs', 'src/sync/mpsc/bounded.rs', 'src/sync/mpsc/chan.rs', 'src/sync/mpsc/list.rs', 'src/sync/mpsc/mod.rs', 'src/sync/mpsc/native_message.rs', 'src/sync/mpsc/unbounded.rs', 'src/sync/notify.rs', 'src/sync/oneshot.rs', 'src/sync/watch.rs', 'src/util/rand/rt.rs')
def sha(data):return hashlib.sha256(data).hexdigest()
def originals():
 result={}
 with tarfile.open(ROOT/"upstream/tokio-1.53.1.crate") as source:
  for item in source.getmembers():
   if item.isdir():continue
   assert item.isfile() and not item.issym() and not item.islnk()
   result["/".join(item.name.split("/")[1:])]=(item.mode,source.extractfile(item).read())
 return result
def exact_delta(original):
 return "".join(line for path in PATCHED for line in difflib.unified_diff(original.get(path,(0,b""))[1].decode().splitlines(keepends=True),(ROOT/path).read_text().splitlines(keepends=True),fromfile="a/"+path if path in original else "/dev/null",tofile="b/"+path))
def maintained():
 return {str(p.relative_to(ROOT)):{"mode":oct(stat.S_IMODE(p.stat().st_mode)),"bytes":p.stat().st_size,"sha256":sha(p.read_bytes())} for p in sorted(ROOT.rglob("*")) if p.is_file() and "target" not in p.relative_to(ROOT).parts and "__pycache__" not in p.relative_to(ROOT).parts and str(p.relative_to(ROOT))!="source-inventory.json"}
