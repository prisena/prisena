#!/usr/bin/env python3
"""Regenerate exact candidate inventory/patch, never resolve dependencies."""
from pathlib import Path
import difflib,hashlib,json,stat,tarfile
ROOT=Path(__file__).resolve().parent
PATCHED = ('src/client.rs', 'src/codec/framed_read.rs', 'src/codec/framed_write.rs', 'src/codec/mod.rs', 'src/codec/native_current_cell.rs', 'src/ext.rs', 'src/frame/data.rs', 'src/frame/headers.rs', 'src/frame/mod.rs', 'src/frame/window_update.rs', 'src/hpack/decoder.rs', 'src/hpack/encoder.rs', 'src/hpack/header.rs', 'src/hpack/table.rs', 'src/lib.rs', 'src/native_bootstrap.rs', 'src/native_connection_origin.rs', 'src/native_current.rs', 'src/native_inner.rs', 'src/native_message_stage.rs', 'src/native_ping.rs', 'src/native_read.rs', 'src/native_raw_response_metadata.rs', 'src/proto/connection.rs', 'src/proto/mod.rs', 'src/proto/ping_pong.rs', 'src/proto/streams/buffer.rs', 'src/proto/streams/mod.rs', 'src/proto/streams/prioritize.rs', 'src/proto/streams/recv.rs', 'src/proto/streams/recv_buffer.rs', 'src/proto/streams/send.rs', 'src/proto/streams/store.rs', 'src/proto/streams/store_slots.rs', 'src/proto/streams/stream.rs', 'src/proto/streams/streams.rs', 'src/server.rs', 'src/share.rs')
ARCHIVE_SHA='6cb093c84e8bd9b188d4c4a8cb6579fc016968d14c99882163cd3ff402a4f155'
def sha(data):return hashlib.sha256(data).hexdigest()
def main():
 originals={}
 with tarfile.open(ROOT/'upstream/h2-0.4.15.crate') as t:
  for m in t.getmembers():
   assert m.isfile();originals['/'.join(m.name.split('/')[1:])]=t.extractfile(m).read()
 patch=[]
 for path in PATCHED:
  patch.extend(difflib.unified_diff(originals.get(path,b'').decode().splitlines(keepends=True),(ROOT/path).read_text().splitlines(keepends=True),fromfile='a/'+path if path in originals else '/dev/null',tofile='b/'+path))
 (ROOT/'native-bootstrap.patch').write_text(''.join(patch))
 files={}
 for p in sorted(ROOT.rglob('*')):
  rel=p.relative_to(ROOT)
  if not p.is_file() or 'target' in rel.parts or '__pycache__' in rel.parts or str(rel)=='source-inventory.json':continue
  assert not p.is_symlink();b=p.read_bytes();files[str(rel)]={'mode':oct(stat.S_IMODE(p.stat().st_mode)),'bytes':len(b),'sha256':sha(b)}
 (ROOT/'source-inventory.json').write_text(json.dumps({'upstreamArchiveSha256':ARCHIVE_SHA,'maintained':files},indent=2)+'\n')
 print(f'h2 candidate: {len(files)} maintained files inventoried; no Cargo/qualification result')
if __name__=='__main__':main()
