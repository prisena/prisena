"""Record actual generated class/JAR bytes; refuse every other class root."""
from pathlib import Path
import fnmatch
import hashlib
import json
import sys
import zipfile

root = Path(__file__).resolve().parent
out = Path(sys.argv[1]).resolve()
inputs = json.loads((out / "build-inputs.json").read_text())
for name, expected in inputs["invocationSourceSha256"].items():
    assert hashlib.sha256((root / name).read_bytes()).hexdigest() == expected, "build source changed: " + name
assert hashlib.sha256((out / "HandshakeFrameBounds.java").read_bytes()).hexdigest() == inputs["invocationSourceSha256"]["tests/HandshakeFrameBounds.java"], "test snapshot differs from invocation"
source = json.loads((out / "source-inventory.json").read_text())
assert (out / "source-inventory.json").read_bytes() == (root / "source-inventory.json").read_bytes(), "source inventory changed during build"
assert hashlib.sha256((out / "source.patch").read_bytes()).hexdigest() == source["patchSha256"]
for item in source["files"]:
    assert hashlib.sha256((out / "checked-source" / item["path"]).read_bytes()).hexdigest() == item["checkedSha256"], item["path"]
classes = {}
for p in sorted((out / "classes").rglob("*")):
    if not p.is_file():
        continue
    relative = str(p.relative_to(out / "classes"))
    assert any(fnmatch.fnmatchcase(relative, pattern) for pattern in source["permittedClassPatterns"]), relative
    classes[relative] = hashlib.sha256(p.read_bytes()).hexdigest()
assert classes
jar = out / "prisena-hdfs-gss-patch.jar"
with zipfile.ZipFile(jar) as archive:
    jar_classes = {n: hashlib.sha256(archive.read(n)).hexdigest()
                   for n in archive.namelist() if n.endswith(".class")}
assert classes == jar_classes
stock = {}
for jarpath, names in [
    (Path("/opt/hadoop/share/hadoop/hdfs/hadoop-hdfs-3.5.0.jar"),
     ["org/apache/hadoop/hdfs/server/datanode/DataXceiver.class",
      "org/apache/hadoop/hdfs/security/token/block/BlockTokenSecretManager.class"]),
    (Path("/opt/hadoop/share/hadoop/common/hadoop-common-3.5.0.jar"),
     ["org/apache/hadoop/security/token/SecretManager.class",
      "org/apache/hadoop/security/token/delegation/AbstractDelegationTokenSecretManager.class"]),
]:
    with zipfile.ZipFile(jarpath) as archive:
        for name in names:
            assert name not in classes
            stock[name] = {"classResource": name, "classSha256": hashlib.sha256(archive.read(name)).hexdigest(), "jarPath": str(jarpath), "jarSha256": hashlib.sha256(jarpath.read_bytes()).hexdigest()}
record = {"scope": "excluded exact two-class proof; no application/provider adoption",
          "sourceCommit": source["upstreamCommit"],
          "compileCohort": inputs["compileCohort"],
          "buildInputs": inputs,
          "sourcePatchSha256": source["patchSha256"],
          "javaVersion": (out / "java-version.txt").read_text(),
          "frameBoundsTest": (out / "frame-bounds-test.txt").read_text(),
          "frameBoundsTestSourceSha256": hashlib.sha256((out / "HandshakeFrameBounds.java").read_bytes()).hexdigest(),
          "patchJarSha256": hashlib.sha256(jar.read_bytes()).hexdigest(),
          "classesSha256": classes, "unmodifiedTokenAuthorizationClasses": stock}
(out / "build-manifest.json").write_text(json.dumps(record, indent=2) + "\n")
print("Only approved class roots packaged:", len(classes))
print("Patch JAR SHA-256:", record["patchJarSha256"])
