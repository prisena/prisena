#!/usr/bin/env python3
"""Bounded Maven Central-only effective-POM resolver for two fixed probe roots."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import time
import xml.etree.ElementTree as ET

BASE = "https://repo.maven.apache.org/maven2/"
ROOTS = [
    ("org.wildfly.security", "wildfly-elytron-sasl-scram", "2.6.0.Final"),
    ("org.wildfly.security", "wildfly-elytron-password-impl", "2.6.0.Final"),
]
NS = {"m": "http://maven.apache.org/POM/4.0.0"}
LIMITS = {"poms": 64, "jars": 32, "fileBytes": 2097152, "totalBytes": 16777216, "requestSeconds": 20, "totalSeconds": 120}

def text(node, tag, default=None):
    child = node.find("m:" + tag, NS)
    return default if child is None or child.text is None else child.text.strip()

def nodes(node, path):
    return node.findall("/".join("m:" + p for p in path.split("/")), NS)

def expand(value, props):
    if value is None:
        return None
    for _ in range(20):
        found = re.findall(r"\$\{([^}]+)\}", value)
        if not found:
            return value
        missing = [key for key in found if key not in props]
        if missing:
            raise RuntimeError("unresolved Maven properties: " + ",".join(missing))
        updated = re.sub(r"\$\{([^}]+)\}", lambda m: str(props[m[1]]), value)
        if updated == value:
            raise RuntimeError("cyclic Maven property: " + value)
        value = updated
    raise RuntimeError("Maven property expansion limit")

def coordinate(group, artifact, version):
    for value in [group, artifact, version]:
        if not value or not re.fullmatch(r"[A-Za-z0-9_.+\-]+", value):
            raise RuntimeError("nonfixed or invalid coordinate component: " + str(value))
    if version in ["LATEST", "RELEASE"] or version.endswith("-SNAPSHOT"):
        raise RuntimeError("mutable version refused: " + version)
    return (group, artifact, version)

def key(dep):
    return (dep["group"], dep["artifact"], dep.get("type", "jar"), dep.get("classifier", ""))

class Resolver:
    def __init__(self, root, reuse=None):
        self.root = root
        self.started = time.monotonic()
        self.models = {}
        self.visiting = set()
        self.downloads = []
        self.edges = []
        self.excluded = []
        self.profile_notes = []
        self.bytes = 0
        self.counts = {"pom": 0, "jar": 0}
        if reuse:
            prior = json.loads(Path(reuse).read_text())
            for row in prior["downloads"]:
                file = root / row["relativePath"]
                if not file.is_file() or hashlib.sha256(file.read_bytes()).hexdigest() != row["sha256"]:
                    raise RuntimeError("owned cached artifact hash mismatch: " + row["relativePath"])
                self.downloads.append(row)
                self.counts[row["extension"]] += 1
                self.bytes += row["bytes"]

    def fetch(self, gav, extension, classifier=""):
        coordinate(*gav)
        suffix = "-" + classifier if classifier else ""
        name = gav[1] + "-" + gav[2] + suffix + "." + extension
        url = BASE + gav[0].replace(".", "/") + "/" + gav[1] + "/" + gav[2] + "/" + name
        dest = self.root / ("poms" if extension == "pom" else "jars") / (gav[0] + "." + name)
        existing = next((r for r in self.downloads if r["url"] == url), None)
        if existing:
            return dest
        limit = LIMITS["poms" if extension == "pom" else "jars"]
        if self.counts[extension] >= limit:
            raise RuntimeError(extension + " count budget exceeded")
        remaining = LIMITS["totalSeconds"] - (time.monotonic() - self.started)
        if remaining <= 0:
            raise RuntimeError("overall download time budget exceeded")
        result = subprocess.run([
            "/usr/bin/curl", "--fail", "--silent", "--show-error",
            "--proto", "=https", "--connect-timeout", "10",
            "--max-time", str(min(LIMITS["requestSeconds"], max(1, int(remaining)))),
            "--max-filesize", str(LIMITS["fileBytes"]), "--output", str(dest), url,
        ], capture_output=True, text=True, timeout=min(LIMITS["requestSeconds"] + 1, remaining + 1))
        if result.returncode:
            dest.unlink(missing_ok=True)
            raise RuntimeError("public artifact fetch failed: " + url + ": " + result.stderr.strip())
        size = dest.stat().st_size
        if size > LIMITS["fileBytes"] or self.bytes + size > LIMITS["totalBytes"]:
            dest.unlink(missing_ok=True)
            raise RuntimeError("artifact/total byte budget exceeded at " + url)
        self.bytes += size
        self.counts[extension] += 1
        self.downloads.append({"coordinate": ":".join(gav), "extension": extension, "classifier": classifier, "url": url, "relativePath": str(dest.relative_to(self.root)), "bytes": size, "sha256": hashlib.sha256(dest.read_bytes()).hexdigest()})
        return dest

    def dep(self, node, props):
        result = {}
        for xml_name, field in [("groupId", "group"), ("artifactId", "artifact"), ("version", "version"), ("scope", "scope"), ("type", "type"), ("classifier", "classifier"), ("optional", "optional")]:
            value = text(node, xml_name)
            if value is not None:
                result[field] = expand(value, props)
        result["_explicit"] = list(result)
        result.setdefault("scope", "compile")
        result.setdefault("type", "jar")
        result.setdefault("classifier", "")
        result.setdefault("optional", "false")
        result["exclusions"] = [(expand(text(e, "groupId"), props), expand(text(e, "artifactId"), props)) for e in nodes(node, "exclusions/exclusion")]
        if not result.get("group") or not result.get("artifact"):
            raise RuntimeError("dependency without group/artifact")
        return result

    def model(self, gav):
        if gav in self.models:
            return self.models[gav]
        if gav in self.visiting:
            raise RuntimeError("parent/BOM model cycle: " + ":".join(gav))
        self.visiting.add(gav)
        root = ET.parse(self.fetch(gav, "pom")).getroot()
        if nodes(root, "distributionManagement/relocation"):
            raise RuntimeError("artifact relocation not admitted: " + ":".join(gav))
        own_props = {p.tag.split("}", 1)[-1]: (p.text or "").strip() for block in nodes(root, "properties") for p in block}
        parent_node = root.find("m:parent", NS)
        parent = None
        parent_gav = None
        if parent_node is not None:
            seed = dict(own_props)
            seed.update({"project.groupId": gav[0], "project.artifactId": gav[1], "project.version": gav[2], "pom.version": gav[2]})
            parent_gav = coordinate(*(expand(text(parent_node, field), seed) for field in ["groupId", "artifactId", "version"]))
            parent = self.model(parent_gav)
        props = dict(parent["properties"]) if parent else {}
        props.update(own_props)
        props.update({"project.groupId": gav[0], "project.artifactId": gav[1], "project.version": gav[2], "pom.groupId": gav[0], "pom.artifactId": gav[1], "pom.version": gav[2]})
        if parent_gav:
            props.update({"project.parent.groupId": parent_gav[0], "project.parent.artifactId": parent_gav[1], "project.parent.version": parent_gav[2], "parent.version": parent_gav[2]})
        actual = (expand(text(root, "groupId", parent_gav[0] if parent_gav else None), props), expand(text(root, "artifactId"), props), expand(text(root, "version", parent_gav[2] if parent_gav else None), props))
        if actual != gav:
            raise RuntimeError("POM coordinate mismatch: " + repr((gav, actual)))
        # Profiles cannot be activated by ambient settings. Stop if dependency-bearing.
        for profile in nodes(root, "profiles/profile"):
            if nodes(profile, "dependencies/dependency") or nodes(profile, "dependencyManagement/dependencies/dependency"):
                raise RuntimeError("dependency-bearing profile requires explicit resolution: " + ":".join(gav) + ":" + str(text(profile, "id")))
            if nodes(profile, "properties"):
                self.profile_notes.append({"coordinate": ":".join(gav), "profile": text(profile, "id"), "handling": "profile properties not activated; unresolved required dependency properties fail closed"})
        dm = dict(parent["management"]) if parent else {}
        raw_dm = [self.dep(n, props) for n in nodes(root, "dependencyManagement/dependencies/dependency")]
        imported = {}
        for dep in raw_dm:
            if dep["scope"] == "import":
                if dep["type"] != "pom" or not dep.get("version"):
                    raise RuntimeError("unknown BOM import: " + repr(dep))
                bom = self.model(coordinate(dep["group"], dep["artifact"], dep["version"]))
                for k, value in bom["management"].items():
                    imported.setdefault(k, value)
        dm.update(imported)
        for dep in raw_dm:
            if dep["scope"] != "import":
                if dep.get("version"):
                    coordinate(dep["group"], dep["artifact"], dep["version"])
                previous = dict(dm.get(key(dep), {}))
                for field, value in dep.items():
                    if field in dep["_explicit"] or field in ["_explicit", "exclusions"] or field not in previous:
                        previous[field] = value
                dm[key(dep)] = previous
        deps = {key(d): dict(d) for d in parent["dependencies"]} if parent else {}
        for n in nodes(root, "dependencies/dependency"):
            dep = self.dep(n, props)
            previous = dict(deps.get(key(dep), {}))
            inherited_explicit = set(previous.get("_explicit", []))
            for field, value in dep.items():
                if field in dep["_explicit"] or field in ["group", "artifact"]:
                    previous[field] = value
            previous.setdefault("type", dep["type"])
            previous.setdefault("classifier", dep["classifier"])
            managed = dm.get(key(previous), {})
            for field in ["version", "scope", "optional"]:
                if field not in previous:
                    if field in managed:
                        previous[field] = managed[field]
                    elif field in dep:
                        previous[field] = dep[field]
            previous["_explicit"] = sorted(inherited_explicit | set(dep["_explicit"]))
            previous["exclusions"] = list(dict.fromkeys(previous.get("exclusions", []) + dep["exclusions"] + managed.get("exclusions", [])))
            deps[key(previous)] = previous
        result = {"coordinate": gav, "parent": parent_gav, "properties": props, "management": dm, "dependencies": list(deps.values()), "packaging": expand(text(root, "packaging", "jar"), props)}
        self.models[gav] = result
        self.visiting.remove(gav)
        return result

    def resolve(self):
        root_models = [self.model(gav) for gav in ROOTS]
        root_management = {}
        for model in root_models:
            for k, dep in model["management"].items():
                if k in root_management and root_management[k].get("version") != dep.get("version"):
                    raise RuntimeError("root dependency-management conflict: " + repr(k))
                root_management[k] = dep
        selected = {}
        queue = [(gav, frozenset(), "compile", None) for gav in ROOTS]
        visited = set()
        while queue:
            gav, inherited_exclusions, inherited_scope, owner = queue.pop(0)
            ga = gav[:2]
            if ga in selected and selected[ga] != gav[2]:
                raise RuntimeError("version conflict refused: " + repr((ga, selected[ga], gav[2])))
            selected[ga] = gav[2]
            visit_key = (gav, inherited_exclusions, inherited_scope)
            if visit_key in visited:
                continue
            visited.add(visit_key)
            model = self.model(gav)
            if model["packaging"] not in ["jar", "bundle"]:
                raise RuntimeError("included non-JAR packaging unsupported: " + repr((gav, model["packaging"])))
            self.fetch(gav, "jar")
            for raw in model["dependencies"]:
                dep = dict(raw)
                if dep["scope"] in ["provided", "test", "system", "import"] or dep["optional"] == "true":
                    self.excluded.append({"from": ":".join(gav), "dependency": dep, "reason": "excluded scope/optional"})
                    continue
                if (dep["group"], dep["artifact"]) in inherited_exclusions or (dep["group"], "*") in inherited_exclusions or ("*", "*") in inherited_exclusions:
                    self.excluded.append({"from": ":".join(gav), "dependency": dep, "reason": "inherited exclusion"})
                    continue
                if dep["scope"] not in ["compile", "runtime"] or dep["type"] != "jar" or dep["classifier"]:
                    raise RuntimeError("unsupported included dependency shape: " + repr(dep))
                managed = root_management.get(key(dep), {})
                if managed.get("version"):
                    dep["version"] = managed["version"]
                child = coordinate(dep["group"], dep["artifact"], dep.get("version"))
                scope = "runtime" if "runtime" in [inherited_scope, dep["scope"]] else "compile"
                self.edges.append({"from": ":".join(gav), "to": ":".join(child), "scope": scope, "declaredVersion": raw.get("version"), "rootManagedVersion": managed.get("version"), "exclusions": dep["exclusions"]})
                queue.append((child, inherited_exclusions | frozenset(dep["exclusions"]), scope, gav))
        return selected

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runtime-root", required=True)
    parser.add_argument("--reuse-manifest")
    args = parser.parse_args()
    root = Path(args.runtime_root).resolve()
    if root.parent != Path("/private/tmp") or not root.name.startswith("prisena-hdfs-elytron-deps-"):
        raise SystemExit("unexpected owned scratch root")
    resolver = Resolver(root, args.reuse_manifest)
    result = {"roots": [":".join(gav) for gav in ROOTS], "origin": BASE, "limits": LIMITS, "scope": "public synthetic-probe dependencies only; no Maven plugins/settings/default repos executed"}
    try:
        selected = resolver.resolve()
        result.update({"status": "resolved", "selected": {":".join(k): v for k, v in selected.items()}})
    except Exception as error:
        result.update({"status": "stopped", "error": str(error)})
    result.update({"elapsedSeconds": time.monotonic() - resolver.started, "bytes": resolver.bytes, "counts": resolver.counts, "downloads": resolver.downloads, "edges": resolver.edges, "excluded": resolver.excluded, "profileNotes": resolver.profile_notes, "resolverSha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest()})
    (root / "dependency-manifest.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({k: result[k] for k in ["status", "elapsedSeconds", "bytes", "counts"]} | ({"error": result["error"]} if "error" in result else {}), indent=2))
    if result["status"] != "resolved":
        raise SystemExit(1)

if __name__ == "__main__":
    main()
