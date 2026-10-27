#!/usr/bin/env python3
"""Capture bounded nonsecret state of only the owned prototype fixture."""
import argparse,datetime,hashlib,json,re
from proof_runtime import local_docker_host, owned_runtime, docker_cli, docker_run
from pathlib import Path

parser=argparse.ArgumentParser()
parser.add_argument("--runtime-root",required=True)
parser.add_argument("--label",required=True)
parser.add_argument("--docker-host",required=True,type=local_docker_host)
args=parser.parse_args()
root,meta=owned_runtime(args.runtime_root)
if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,63}",args.label):
    raise SystemExit("safe observation label required")
name=meta["name"]
cli=docker_cli(root,args.docker_host)
def call(parts):
    return docker_run(cli,*parts,timeout=15).stdout
inspected=json.loads(call(["inspect",name]))[0]
assert inspected["Config"]["Labels"].get("org.prisena.proof")==name
program='''import pathlib,hashlib,json,xml.etree.ElementTree as E
root=pathlib.Path("/proof")
hashes={}
for p in (root/"config").iterdir():
    if p.is_file() and p.suffix in [".xml",".conf",".sh"]:
        if p.stat().st_size>131072:raise RuntimeError("configuration size exceeded")
        hashes[p.name]=hashlib.sha256(p.read_bytes()).hexdigest()
public={}
for name in ["core-site.xml","hdfs-site.xml"]:
    tree=E.parse(root/"config"/name)
    public[name]={p.findtext("name"):p.findtext("value") for p in tree.getroot().findall("property")}
lines={}
for name in ["datanode.log","kdc-events.log"]:
    p=root/"logs"/name
    if p.exists():
        if p.stat().st_size>16777216:raise RuntimeError("log file exceeded configured allowance")
        selected=[line for line in p.read_text(errors="replace").splitlines() if ("PRISENA_GSS_PROOF_V1" in line or ("ISSUE:" in line and "etypes {rep=" in line))]
        lines[name]=selected[-32:]
print(json.dumps({"configurationSha256":hashes,"publicConfiguration":public,"sanitizedMarkers":lines,"realm":(root/"control"/"realm").read_text().strip(),"mode":(root/"control"/"mode").read_text().strip()}))
'''
details=json.loads(call(["exec",name,"python3","-c",program]))
network=json.loads(call(["network","inspect",name]))[0]
record={"capturedAtUtc":datetime.datetime.now(datetime.timezone.utc).isoformat(),"label":args.label,"containerName":name,"containerId":inspected["Id"],"state":{k:inspected["State"].get(k) for k in ["Status","ExitCode","OOMKilled","StartedAt"]},"imageId":inspected["Image"],"ports":inspected["NetworkSettings"]["Ports"],"network":{"name":name,"internal":network["Internal"],"driver":network["Driver"]},"details":details,"scope":"runtime observations only; publicVector/configuration do not alone establish actual token or native GSS protection"}
destination=root/"observations"/(datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")+"-"+args.label+".json")
destination.write_text(json.dumps(record,indent=2)+"\n")
print(destination)
