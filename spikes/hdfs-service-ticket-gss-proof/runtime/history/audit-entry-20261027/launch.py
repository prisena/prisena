#!/usr/bin/env python3
"""Launch/restart only an ownership-labelled prototype fixture; never builds/pulls."""
import argparse,datetime,hashlib,json,os
from pathlib import Path
import shutil,subprocess,zipfile

IMAGE="sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775"
SOCKET="unix:///Users/xunixhuang/.docker/run/docker.sock"
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--runtime-root",required=True)
    parser.add_argument("--mode",choices=["stock-gss","patched"],required=True)
    parser.add_argument("--restart",action="store_true")
    parser.add_argument("--patch-jar")
    args=parser.parse_args()
    source=Path(__file__).resolve().parent
    scaffold_inputs={p.name:p.read_bytes() for p in sorted(source.iterdir()) if p.is_file() and p.suffix in [".py",".sh"]}
    root=Path(args.runtime_root).resolve()
    if root.parent!=Path("/private/tmp") or not root.name.startswith("prisena-hdfs-service-ticket-proof-"):
        raise SystemExit("unexpected prototype root")
    meta=json.loads((root/"runtime.json").read_text())
    assert meta["runtimeRoot"]==str(root) and meta["image"]==IMAGE
    name=meta["name"]
    cli=["docker","--config",str(root/"docker-config"),"--host",SOCKET]
    def run(*parts,check=True):
        return subprocess.run(cli+list(parts),text=True,capture_output=True,check=check)
    image=json.loads(run("image","inspect",IMAGE).stdout)[0]
    assert image["Id"]==IMAGE and image["Os"]=="linux" and image["Architecture"]=="arm64"
    if args.mode=="patched":
        if not args.patch_jar:
            raise SystemExit("patched mode requires explicit approved patch JAR")
        patch=Path(args.patch_jar).resolve()
        build_path=patch.parent/"build-manifest.json"
        build=json.loads(build_path.read_text())
        actual_jar_sha=hashlib.sha256(patch.read_bytes()).hexdigest()
        if build.get("patchJarSha256")!=actual_jar_sha or build.get("sourceCommit")!="dbcc7cd797100e6b32cd84f85b53a5193a5f9af0":
            raise SystemExit("patch artifact/source cohort mismatch")
        inventory_path=Path(__file__).resolve().parent.parent/"server"/"source-inventory.json"
        inventory=json.loads(inventory_path.read_text())
        if build.get("sourcePatchSha256")!=inventory.get("patchSha256"):
            raise SystemExit("current approved source patch differs from compiled artifact")
        with zipfile.ZipFile(patch) as jar:
            actual_classes={member:hashlib.sha256(jar.read(member)).hexdigest() for member in jar.namelist() if member.endswith(".class")}
            if actual_classes!=build.get("classesSha256"):
                raise SystemExit("patch class hashes differ from build record")
            for member in jar.namelist():
                if not member.endswith(".class"):continue
                prefix="org/apache/hadoop/hdfs/protocol/datatransfer/sasl/"
                stem=member.removeprefix(prefix).removesuffix(".class")
                if not member.startswith(prefix) or stem.split("$",1)[0] not in ["SaslParticipant","SaslDataTransferServer"]:
                    raise SystemExit("patch JAR class outside approved two-class cohort: "+member)
        shutil.copyfile(patch,root/"patch"/"prisena-hdfs-gss-patch.jar")
        (root/"patch").chmod(0o755)
        (root/"patch"/"prisena-hdfs-gss-patch.jar").chmod(0o644)
    present=run("inspect",name,check=False)
    if present.returncode==0:
        existing=json.loads(present.stdout)[0]
        assert existing["Config"]["Labels"].get("org.prisena.proof")==name
        if not args.restart:raise SystemExit("owned container exists; use explicit --restart")
        if existing["State"]["Running"]:run("stop","--timeout","20",name)
        run("rm",name)
    for kind in ["volume","network"]:
        present=run(kind,"inspect",name,check=False)
        if present.returncode==0:
            existing=json.loads(present.stdout)[0]
            assert existing.get("Labels",{}).get("org.prisena.proof")==name
            if kind=="network" and existing.get("Internal"):
                if not args.restart or existing.get("Containers"):
                    raise SystemExit("owned internal network correction requires explicit stopped restart")
                run("network","rm",name)
                run("network","create","--label","org.prisena.proof="+name,name)
        elif kind=="volume":
            run("volume","create","--label","org.prisena.proof="+name,name)
        else:
            run("network","create","--label","org.prisena.proof="+name,name)
    command=[
        "run","-d","--name",name,"--hostname","prisena-hdfs-gss-fixture",
        "--label","org.prisena.proof="+name,"--network",name,
        "--read-only","--tmpfs","/tmp:rw,nosuid,nodev,size=128m,mode=1777",
        "--memory","2g","--cpus","2","--pids-limit","512",
        "--ulimit","fsize=16777216:16777216",
        "--log-driver","json-file","--log-opt","max-size=1m","--log-opt","max-file=2",
        "-e","PROOF_DN_MODE="+args.mode,"-e","HADOOP_HEAPSIZE_MAX=256",
        "-p","127.0.0.1:19100:19100","-p","127.0.0.1:19966:19966",
        "-p","127.0.0.1:61188:61188/tcp","-p","127.0.0.1:61188:61188/udp",
        "--mount","type=volume,source="+name+",target=/proof",
        "--mount","type=bind,source="+str(source)+",target=/scaffold,readonly",
        "--mount","type=bind,source="+str(root/"fixture")+",target=/fixture,readonly",
        "--mount","type=bind,source="+str(root/"patch")+",target=/proof-patch,readonly",
        "--entrypoint","/usr/bin/timeout",IMAGE,"3600","/bin/bash","/scaffold/start_services.sh",
    ]
    cid=run(*command).stdout.strip()
    now=datetime.datetime.now(datetime.timezone.utc)
    record={"scope":"synthetic service-ticket-only GSS prototype; no application adoption","startedAtUtc":now.isoformat(),"deadlineUtc":(now+datetime.timedelta(seconds=3600)).isoformat(),"mode":args.mode,"containerName":name,"containerId":cid,"ownedVolume":name,"ownedNetwork":name,"networkInternal":False,"image":{key:image.get(key) for key in ["Id","Os","Architecture","Size","RepoDigests"]},"commandArguments":command,"scaffoldSha256":{name:hashlib.sha256(content).hexdigest() for name,content in scaffold_inputs.items()},"prototypeKeys":{"permittedTicketAndSessionEnctypes":[20,19],"secretManagerConfiguredAlgorithm":"HmacSHA256","secretManagerConfiguredBits":256,"configurationIsNotNegotiationEvidence":True}}
    if args.mode=="patched":
        record["patchJarSha256"]=hashlib.sha256((root/"patch"/"prisena-hdfs-gss-patch.jar").read_bytes()).hexdigest()
        record["patchBuildManifestSha256"]=hashlib.sha256(build_path.read_bytes()).hexdigest()
        record["approvedSourceInventorySha256"]=hashlib.sha256(inventory_path.read_bytes()).hexdigest()
        record["patchBuildRecord"]=build
    destination=root/"observations"/(now.strftime("%Y%m%dT%H%M%SZ")+"-"+args.mode+"-launch.json")
    snapshot=destination.with_suffix("")
    snapshot.mkdir(mode=0o700)
    for basename,content in scaffold_inputs.items():(snapshot/basename).write_bytes(content)
    record["scaffoldSnapshotDirectory"]=str(snapshot)
    destination.write_text(json.dumps(record,indent=2)+"\n")
    (root/"current-launch.json").write_text(json.dumps(record,indent=2)+"\n")
    print(json.dumps({"runtime":str(root),"name":name,"mode":args.mode,"containerId":cid,"deadlineUtc":record["deadlineUtc"]},indent=2))
if __name__=="__main__":main()
