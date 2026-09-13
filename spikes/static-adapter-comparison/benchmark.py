"""Paired native builds; run only inside a prepare.py disposable copy."""
import difflib
import hashlib
import json
import subprocess
from pathlib import Path
from smoke import smoke
from prepare import file_sha256, verify_source_manifest

def artifact_fresh(run):
    artifacts = {}
    for line in (run / "stdout.log").read_text().splitlines():
        try: event = json.loads(line)
        except json.JSONDecodeError: continue
        if event.get("reason") == "compiler-artifact":
            name = event["target"]["name"].replace("_", "-")
            if name.startswith("comparison-") or name.startswith("prisena-"):
                artifacts[name] = event["fresh"]
    return artifacts

def main():
    project = Path(__file__).resolve().parent
    repo = project.parent.parent
    manifest_path = repo / "source-manifest.json"
    if not manifest_path.is_file():
        raise RuntimeError("run benchmark only in a prepare.py disposable copy")
    manifest_sha256 = file_sha256(manifest_path)
    source_verifications = []
    def verify_sources(label, overrides=None):
        result = verify_source_manifest(repo, overrides, manifest_sha256)
        source_verifications.append({"label": label, **result})
    verify_sources("before-first-build")
    results = project / "results"
    results.mkdir(exist_ok=False)
    targets = {mode: project / f"target/{mode}" for mode in ["direct", "injected"]}
    harness = repo / "scripts/measure-dev-build.mjs"
    records = {}
    def build(label, mode):
        output = results / label
        args = ["node", str(harness), "--label", label, "--cwd", str(project),
                "--output-dir", str(output), "--cargo-target-dir", str(targets[mode]),
                "--env", "MACOSX_DEPLOYMENT_TARGET=26.0", "--",
                "cargo", "build", "--locked", "--offline", "-p", f"comparison-{mode}",
                "--timings", "--message-format=json"]
        subprocess.run(args, check=True)
        record = json.loads((output / "summary.json").read_text())
        record["localArtifactsFresh"] = artifact_fresh(output)
        record["binaryBytes"] = (targets[mode] / "debug" / f"comparison-{mode}").stat().st_size
        records[label] = record
    for mode in targets:
        if targets[mode].exists(): raise RuntimeError("cold target already exists")
        build(f"{mode}-cold", mode)
        build(f"{mode}-warm", mode)
    smoke(project, targets, results / "before")
    verify_sources("after-before-smoke")
    source = repo / "crates/prisena-paimon/src/quick_look.rs"
    original = source.read_text()
    before = "fn distinct<'a>(values: impl Iterator<Item = &'a str>) -> Vec<&'a str> {\n    let mut seen = BTreeSet::new();"
    after = before.replace("BTreeSet::new()", "std::collections::HashSet::new()")
    if original.count(before) != 1:
        raise RuntimeError("reviewed real implementation helper changed")
    changed = original.replace(before, after, 1)
    source_relative = "crates/prisena-paimon/src/quick_look.rs"
    changed_sha256 = hashlib.sha256(changed.encode()).hexdigest()
    verify_sources("before-mutation")
    (results / "implementation.patch").write_text("".join(difflib.unified_diff(
        original.splitlines(keepends=True), changed.splitlines(keepends=True),
        fromfile="a/crates/prisena-paimon/src/quick_look.rs", tofile="b/crates/prisena-paimon/src/quick_look.rs")))
    try:
        source.write_text(changed)
        for mode in targets:
            build(f"{mode}-implementation-change", mode)
        smoke(project, targets, results / "after", results / "before")
        verify_sources("after-after-smoke", {source_relative: changed_sha256})
    finally:
        if source.read_text() != changed:
            raise RuntimeError("source changed externally; refusing to overwrite it during restore")
        source.write_text(original)
        verify_sources("after-restore")
    candidate = records["injected-implementation-change"]["localArtifactsFresh"]
    assert all(candidate.get(name) is True for name in [
        "comparison-core-injected", "comparison-shell-injected"]), candidate
    control = records["direct-implementation-change"]["localArtifactsFresh"]
    assert all(control.get(name) is False for name in [
        "comparison-core-direct", "comparison-shell-direct"]), control
    report = {
        "passed": True, "runs": records,
        "sourceBeforeSha256":hashlib.sha256(original.encode()).hexdigest(),
        "sourceChangedSha256":changed_sha256,
        "sourceRestored":source.read_text() == original,
        "sourceManifestSha256":manifest_sha256,
        "sourceVerifications":source_verifications,
        "mutation":"Real first-seen distinct helper: BTreeSet to HashSet membership; output Vec and iteration order preserved.",
        "contractChange":"Unmeasured. Historical transition changes shared model and later interfaces; no implementation-only whole-file rollback is claimed.",
        "limits":"Small selected-format hosts and real Tauri MockRuntime commands. Not production core/shell timings, GUI acceptance, or plugin migration."
    }
    (results / "comparison.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({"passed":True,"report":str(results / "comparison.json")},indent=2))

if __name__ == "__main__": main()
