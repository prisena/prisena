#!/usr/bin/env python3
"""Verify immutable h2 archive, complete modes, exact delta and maintained files."""
from pathlib import Path
import difflib,hashlib,json,stat,tarfile
ROOT=Path(__file__).resolve().parent
ARCHIVE_SHA='6cb093c84e8bd9b188d4c4a8cb6579fc016968d14c99882163cd3ff402a4f155'
PATCHED = ('src/client.rs', 'src/codec/framed_read.rs', 'src/codec/framed_write.rs', 'src/codec/mod.rs', 'src/codec/native_current_cell.rs', 'src/ext.rs', 'src/frame/data.rs', 'src/frame/headers.rs', 'src/frame/mod.rs', 'src/frame/window_update.rs', 'src/hpack/decoder.rs', 'src/hpack/encoder.rs', 'src/hpack/header.rs', 'src/hpack/table.rs', 'src/lib.rs', 'src/native_bootstrap.rs', 'src/native_connection_origin.rs', 'src/native_current.rs', 'src/native_inner.rs', 'src/native_message_stage.rs', 'src/native_ping.rs', 'src/native_read.rs', 'src/native_raw_response_metadata.rs', 'src/proto/connection.rs', 'src/proto/mod.rs', 'src/proto/ping_pong.rs', 'src/proto/streams/buffer.rs', 'src/proto/streams/mod.rs', 'src/proto/streams/prioritize.rs', 'src/proto/streams/recv.rs', 'src/proto/streams/recv_buffer.rs', 'src/proto/streams/send.rs', 'src/proto/streams/store.rs', 'src/proto/streams/store_slots.rs', 'src/proto/streams/stream.rs', 'src/proto/streams/streams.rs', 'src/server.rs', 'src/share.rs')
def sha(data):return hashlib.sha256(data).hexdigest()
def main():
 archive=ROOT/'upstream/h2-0.4.15.crate';assert sha(archive.read_bytes())==ARCHIVE_SHA
 recorded=json.loads((ROOT/'upstream/inventory.json').read_text());assert recorded['archiveSha256']==ARCHIVE_SHA
 entries={e['path']:e for e in recorded['inventory']};originals={}
 with tarfile.open(archive) as t:
  for m in t.getmembers():
   assert m.isfile(),m.name;path='/'.join(m.name.split('/')[1:]);data=t.extractfile(m).read();e=entries[path]
   assert m.mode==int(e['mode'],8) and len(data)==e['bytes'] and sha(data)==e['sha256'],path
   originals[path]=data
 assert len(originals)==67 and originals.keys()==entries.keys(),'incomplete original inventory'
 for path,data in originals.items():
  p=ROOT/path;assert not p.is_symlink() and stat.S_IMODE(p.stat().st_mode)==int(entries[path]['mode'],8),path
  if path not in PATCHED:assert p.read_bytes()==data,f'unapproved original edit {path}'
 delta=[]
 for path in PATCHED:
  delta.extend(difflib.unified_diff(originals.get(path,b'').decode().splitlines(keepends=True),(ROOT/path).read_text().splitlines(keepends=True),fromfile='a/'+path if path in originals else '/dev/null',tofile='b/'+path))
 assert (ROOT/'native-bootstrap.patch').read_bytes()==''.join(delta).encode(),'exact patch drift'
 inventory=json.loads((ROOT/'source-inventory.json').read_text());assert inventory['upstreamArchiveSha256']==ARCHIVE_SHA
 expected=inventory['maintained'];actual={str(p.relative_to(ROOT)) for p in ROOT.rglob('*') if p.is_file() and 'target' not in p.relative_to(ROOT).parts and '__pycache__' not in p.relative_to(ROOT).parts}
 assert actual==set(expected)|{'source-inventory.json'},f'unexpected files {actual^(set(expected)|{"source-inventory.json"})}'
 for path,e in expected.items():
  p=ROOT/path;assert not p.is_symlink();b=p.read_bytes();assert len(b)==e['bytes'] and sha(b)==e['sha256'] and stat.S_IMODE(p.stat().st_mode)==int(e['mode'],8),path
 print(f'h2 0.4.15: original 67-file archive/modes, exact {len(PATCHED)}-file patch and {len(expected)} maintained files verified; no caller/native qualification')
if __name__=='__main__':main()
