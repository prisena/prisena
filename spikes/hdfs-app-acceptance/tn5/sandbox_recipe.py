#!/usr/bin/env python3
"""Print exact isolated compiler/packing argv; never executes it or any service."""
import argparse,json
from pathlib import Path
def main():
 a=argparse.ArgumentParser();a.add_argument('--stage',choices=['compile','pack'],required=True);a.add_argument('--packet',type=Path,required=True);a.add_argument('--output',type=Path,required=True);a.add_argument('--modules',type=Path,required=True);a.add_argument('--compile-output',type=Path);a.add_argument('--root-frozen-compile-receipt-sha256');a.add_argument('--docker-cli',default='/usr/local/bin/docker');v=a.parse_args()
 p=v.packet.resolve();c=json.loads((p/'reproducer-contract.json').read_text());recipe=json.loads((p/'sandbox-recipe.json').read_text());argv=[v.docker_cli,'run','--rm','--pull=never','--network=none','--read-only','--cap-drop=ALL','--security-opt=no-new-privileges','--cpus=2','--memory=768m','--pids-limit=96','--ipc=none','--tmpfs','/tmp:rw,nosuid,nodev,noexec,size=64m,mode=1777']
 for host,target,readonly in [(p,'/packet',True),(p/'input','/input',True),(p/'receiver-input','/receiver-input',True),(v.modules.resolve(),'/modules',True),(v.output.resolve(),'/output',False)]:argv+=['--mount','type=bind,source='+str(host)+',target='+target+(',readonly' if readonly else '')]
 if v.stage=='pack':
  if v.compile_output is None or not v.root_frozen_compile_receipt_sha256:raise ValueError('pack requires exact actual compile output plus external Root-frozen receipt SHA')
  argv+=['--mount','type=bind,source='+str(v.compile_output.resolve())+',target=/compile,readonly']
 script='/packet/compile_gates.py' if v.stage=='compile' else '/packet/pack_qualified_classes.py'
 argv+=['--entrypoint','/usr/bin/python3',c['image'],'-I','-B',script]
 if v.stage=='compile':argv+=['--output','/output/run']
 else:argv+=['--packet','/packet','--compile-output','/compile','--policy-manifest','/packet/effective-policy-contract.json','--output','/output/run','--expected-compile-receipt-sha256',v.root_frozen_compile_receipt_sha256,'--pack']
 print(json.dumps({'status':'PRINT_ONLY_NOT_EXECUTED','argv':argv,'resourceAndCleanupContract':recipe,'permissions':'AH sole actual executor; source install only after entire1399 original12 exit and source-before/after closure; liveDN/App postCODE only'},indent=2))
if __name__=='__main__':main()
