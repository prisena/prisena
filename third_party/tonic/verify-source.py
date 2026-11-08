#!/usr/bin/env python3
from pathlib import Path
import difflib,hashlib,json,stat,tarfile
ROOT=Path(__file__).resolve().parent
ARCHIVE_NAME='tonic-0.14.6.crate'
ARCHIVE_SHA='ac2a5518c70fa84342385732db33fb3f44bc4cc748936eb5833d2df34d6445ef'
PATCHED = ('Cargo.toml', 'src/body.rs', 'src/client/grpc.rs', 'src/client/grpc/native_encoded.rs', 'src/client/grpc/native_response.rs', 'src/client/mod.rs', 'src/codec/buffer.rs', 'src/codec/decode.rs', 'src/server/grpc.rs', 'src/status.rs', 'src/transport/channel/endpoint.rs', 'src/transport/channel/mod.rs', 'src/transport/channel/native_raw.rs', 'src/transport/channel/service/add_origin.rs', 'src/transport/channel/service/connection.rs', 'src/transport/channel/service/executor.rs', 'src/transport/channel/service/mod.rs', 'src/transport/channel/service/user_agent.rs', 'src/transport/server/incoming.rs', 'src/transport/server/io_stream.rs', 'src/transport/server/mod.rs', 'src/transport/server/native_qualified.rs', 'src/transport/server/native_raw_body_data.rs', 'src/transport/server/native_source.rs', 'src/transport/server/ordinary_source.rs', 'src/transport/service/grpc_timeout.rs')
def sha(x):return hashlib.sha256(x).hexdigest()
def originals():
 archive=ROOT/'upstream'/ARCHIVE_NAME;assert sha(archive.read_bytes())==ARCHIVE_SHA
 entries={e['path']:e for e in json.loads((ROOT/'upstream/inventory.json').read_text())['inventory']};old={}
 with tarfile.open(archive) as t:
  for m in t.getmembers():
   assert m.isfile();path='/'.join(m.name.split('/')[1:]);data=t.extractfile(m).read();item=entries[path]
   assert m.mode==int(item['mode'],8) and len(data)==item['bytes'] and sha(data)==item['sha256'];old[path]=data
 assert old.keys()==entries.keys()
 return old,entries
def patch(old):
 out=[]
 for path in PATCHED:out.extend(difflib.unified_diff(old.get(path,b'').decode().splitlines(keepends=True),(ROOT/path).read_text().splitlines(keepends=True),fromfile='a/'+path if path in old else '/dev/null',tofile='b/'+path))
 return ''.join(out).encode()
def files():return {str(p.relative_to(ROOT)):p for p in ROOT.rglob('*') if p.is_file() and 'target' not in p.relative_to(ROOT).parts and '__pycache__' not in p.relative_to(ROOT).parts and str(p.relative_to(ROOT))!='source-inventory.json'}

if __name__=='__main__':
 old,entries=originals()
 for name,b in old.items():
  p=ROOT/name;assert not p.is_symlink() and stat.S_IMODE(p.stat().st_mode)==int(entries[name]['mode'],8),name
  if name not in PATCHED:assert p.read_bytes()==b,name
 assert (ROOT/'native-bootstrap.patch').read_bytes()==patch(old),'exact patch drift'
 inv=json.loads((ROOT/'source-inventory.json').read_text());assert inv['upstreamArchiveSha256']==ARCHIVE_SHA
 expected=inv['maintained'];actual=files();assert actual.keys()==expected.keys(),actual.keys()^expected.keys()
 for name,p in actual.items():
  e=expected[name];b=p.read_bytes();assert not p.is_symlink() and len(b)==e['bytes'] and sha(b)==e['sha256'] and stat.S_IMODE(p.stat().st_mode)==int(e['mode'],8),name
 print(f'{ARCHIVE_NAME}: complete {len(old)}-file immutable archive/modes, exact {len(PATCHED)}-source delta and maintained inventory verified; no caller/pin/native qualification')
