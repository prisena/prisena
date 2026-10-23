#!/usr/bin/env python3
"""Fail-closed build-cohort check; does not run Cargo or grant source authority."""
from __future__ import annotations
import argparse
import hashlib
import importlib.util
import json
import platform
import re
import sys
import time
import tomllib
sys.dont_write_bytecode=True
from pathlib import Path

PINS = {
    "arrow-avro": "59.3.0", "arrow-array": "59.3.0", "arrow-buffer": "59.3.0",
    "arrow-data": "59.3.0", "bytes": "1.12.1",
    "arrow-schema": "59.3.0", "serde_json": "1.0.151", "serde": "1.0.229",
    "serde_core": "1.0.229", "indexmap": "2.14.0", "hashbrown": "0.17.1", "flate2": "1.1.9", "zlib-rs": "0.6.6",
}
# Reviewed published constructor identities from the application Cargo.lock.
# The selected ArrowAvro source is separately inventoried, never a registry substitute.
REGISTRY_SOURCE = "registry+https://github.com/rust-lang/crates.io-index"
REGISTRY_CHECKSUMS = {
    'arrow-array': '1e5f6adeffdf587d7a31db5d2266189624b526730cd3627f9ff9fedae97ad584',
    'arrow-buffer': '097d193003ce7995d5d087089069ec2a6e0187faf5a6f8c9f38af2645d987182',
    'arrow-data': '9ba2f832eaeca24b8f26143dba750e42ee4ab51cf7d65e701ca9607cfda9f358',
    'arrow-schema': '10fab8d4563491417ba801fab29d205104d20d4bdf37bda6cd1cf425cff598cd',
    'bytes': 'fc652a48c352aef3ea3aed32080501cf3ef6ed5da78602a020c991775b0aff04',
    'serde_json': 'c841b55ecdae098c80dcae9cf767f6f8a0c2cdb3416bbef72181df4d0fe73f14',
    'serde': '4148590afebada386688f18773da617792bf2ef03ffc1e4cbd2b1d45b023e0ba',
    'serde_core': '67dca2c9c51e58a4791a4b1ed58308b39c64224d349a935ab5039aa360942a48',
    'indexmap': 'd466e9454f08e4a911e14806c24e16fba1b4c121d1ea474396f396069cf949d9',
    'hashbrown': 'ed5909b6e89a2db4456e54cd5f673791d7eca6732202bbf2a9cc504fe2f9b84a',
    'flate2': '843fba2746e448b37e26a819579957415c8cef339bf08564fe8b7ddbd959573c',
    'zlib-rs': 'b142a20ec14a91d5bc708c1dc21b080c550113d8aa77afa29635673a65dd02c5',
}

AVRO_FEATURES = {"default", "deflate", "snappy", "zstd", "bzip2", "xz", "crc", "flate2", "snap"}
JSON_FEATURES = {"default", "std", "indexmap", "preserve_order"}
FLATE_FEATURES = {"any_impl", "any_zlib", "default", "miniz_oxide", "rust_backend", "zlib-rs"}
ICEBERG_CHECKS_MANIFEST = Path("third_party/iceberg-rust/checks/Cargo.toml")
# Source-backed additions apply only to this exact accepting workspace. In
# serde_json1.0.151 Cargo.toml, alloc forwards serde_core/alloc; every source cfg
# using alloc is std || alloc, already selected by this std cohort. MapImpl is
# still selected only by preserve_order (src/map.rs), and Number still excludes
# arbitrary_precision. indexmap2.14.0's serde feature adds src/serde.rs impls;
# its src/map.rs IndexMap fields and Map construction are unchanged. In
# particular serde_json's own Map visitor does not use IndexMap Deserialize.
# These facts admit neither arbitrary feature supersets nor a new old caller.
# The ordinary accepting build proved that package metadata reports the merged
# package feature view, while its actual normal library units have narrower
# feature sets. Authenticate both contexts separately; metadata is not an rlib.
# Package/source IDs and actual fingerprint/event dependency edges stay shared.
ICEBERG_METADATA_JSON_FEATURES = {"alloc", "default", "indexmap", "preserve_order", "std"}
ICEBERG_METADATA_INDEXMAP_FEATURES = {"default", "serde", "std"}
ICEBERG_COMPILED_JSON_FEATURES = {"default", "indexmap", "preserve_order", "std"}
ICEBERG_COMPILED_INDEXMAP_FEATURES = {"default", "std"}

class Refusal(Exception):
    pass

def need(condition: bool, message: str) -> None:
    if not condition:
        raise Refusal(message)

def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()

def accepting_workspace(root: Path, build_manifest: Path) -> bool:
    """Return the exact Iceberg profile; keep the two legacy profiles unchanged."""
    root, build_manifest = root.resolve(), build_manifest.resolve()
    if build_manifest in {root / "Cargo.toml", root / "spikes/ocf-complete-consumer/Cargo.toml"}:
        return False
    need(build_manifest == root / ICEBERG_CHECKS_MANIFEST, "unadmitted accepting workspace")
    return True

def iceberg_profile(root: Path | None, build_manifest: Path | None) -> bool:
    if build_manifest is None:
        return False
    need(root is not None, "accepting workspace requires its selected root")
    return accepting_workspace(root, build_manifest)

def iceberg_feature_sets(native: bool, *, phase: str) -> dict[str, set[str]]:
    need(phase in {"metadata", "compiled"}, "unadmitted Iceberg feature context")
    own = {"default", "checked-records", "complete-records"}
    if native:
        own |= {"complete-native-deflate", "deflate"}
    return {
        "OCF": own,
        "ArrowAvro": {"deflate", "flate2"} if native else set(),
        "JSON": (ICEBERG_METADATA_JSON_FEATURES if phase == "metadata"
                 else ICEBERG_COMPILED_JSON_FEATURES),
        "IndexMap": (ICEBERG_METADATA_INDEXMAP_FEATURES if phase == "metadata"
                     else ICEBERG_COMPILED_INDEXMAP_FEATURES),
        "ArrowBuffer": set(),
    }

def check_iceberg_features(actual: dict[str, set[str]], native: bool, *, phase: str) -> None:
    for name, expected in iceberg_feature_sets(native, phase=phase).items():
        need(actual[name] == expected,
             f"Iceberg accepting {phase} {name} features differ from exact cohort")

def source_inputs(root: Path,build_manifest:Path) -> dict[str, str]:
    files = [root / "Cargo.toml",root / "Cargo.lock", root / "rust-toolchain.toml", root / "crates/prisena-ocf/Cargo.toml", Path(__file__).resolve(),build_manifest,build_manifest.with_name("Cargo.lock")]
    if build_manifest.parent!=root:
        for folder in ["src","examples","fixtures"]:
            files+=list((build_manifest.parent/folder).rglob("*"))
    files += list((root / "crates/prisena-ocf/src").rglob("*"))
    if accepting_workspace(root, build_manifest):
        # The bridge directly preflights Header schema/partition-spec JSON. Its
        # selected source is part of this stamp, not just an unstamped path edge.
        preflight = root / "crates/prisena-json"
        need((preflight / "Cargo.toml").is_file() and (preflight / "src/lib.rs").is_file(),
             "missing selected JSON preflight source")
        files.append(preflight / "Cargo.toml")
        files += list((preflight / "src").rglob("*"))
    reader=root/"third_party/arrow-avro"
    inventory=json.loads((reader/"source-inventory.json").read_text())
    for name,hashes in inventory.items():
        need(not Path(name).is_absolute() and ".."not in Path(name).parts,"unsafe reader inventory path")
        need(digest(reader/name)==hashes["checked"],f"reader inventory changed: {name}")
        files.append(reader/name)
    files += [reader/name for name in ["source-inventory.json","checked-reader.patch","verify-source.py","README.prisena.md","checks/Cargo.toml","checks/Cargo.lock"]]
    return {str(p.relative_to(root)): digest(p) for p in sorted(set(files)) if p.is_file()}

def verify_reader(root:Path,archive:Path)->dict:
    verifier=root/"third_party/arrow-avro/verify-source.py"
    spec=importlib.util.spec_from_file_location("ocf_checked_reader_inventory",verifier)
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    module.verify(archive,verifier.parent)
    return {"archive":str(archive.resolve()),"archive_sha256":digest(archive),"verifier_sha256":digest(verifier),"inventory_sha256":digest(verifier.with_name("source-inventory.json"))}

def node_features(node: dict) -> set[str]:
    value = node["features"]
    return set(json.loads(value) if isinstance(value, str) else value)

class Artifacts:
    def __init__(self, ocf: Path):
        self.base = ocf.parent.parent.parent
        need(self.base.name in {"debug", "release"}, "expected a normal debug/release fingerprint path")
        self.index: dict[tuple[str, int], list[Path]] = {}
        self.hash_index: dict[int, list[Path]] = {}
        for folder in (self.base / ".fingerprint").iterdir():
            for marker in folder.glob("lib-*"):
                if marker.suffix == ".json":
                    continue
                value = marker.read_text().strip()
                if re.fullmatch(r"[0-9a-f]{16}", value):
                    key = (marker.name.removeprefix("lib-"), int.from_bytes(bytes.fromhex(value), "little"))
                    self.index.setdefault(key, []).append(marker.with_suffix(".json"))
                    self.hash_index.setdefault(key[1], []).append(marker.with_suffix(".json"))
        self.records: dict[str, dict] = {}

    def load(self, fp: Path) -> dict:
        key = str(fp.resolve())
        if key in self.records:
            return self.records[key]
        need(fp.name.startswith("lib-") and fp.suffix == ".json", "explicit library fingerprint required")
        value = json.loads(fp.read_text())
        need(value.get("rustc")==17329007180185699724,"unadmitted compiled rustc fingerprint")
        need(value.get("rustflags") == [], "non-default Rust flags are outside this constructor proof")
        name = fp.stem.removeprefix("lib-")
        suffix = fp.parent.name.rsplit("-", 1)[1]
        candidates = [self.base / "deps" / f"lib{name}-{suffix}{ext}" for ext in (".rlib", ".dylib")]
        candidates = [p for p in candidates if p.exists()]
        need(len(candidates) == 1, f"missing or ambiguous actual artifact for {fp}")
        artifact = candidates[0]
        record = {"fingerprint": str(fp.resolve()), "fingerprint_sha256": digest(fp), "artifact": str(artifact.resolve()), "artifact_sha256": digest(artifact), "value": value, "edges": {}}
        self.records[key] = record
        for _, dependency, _, hash_value in value["deps"]:
            if dependency == "build_script_build":
                continue
            matches = self.index.get((dependency, hash_value), [])
            if not matches:
                # Cargo's dependency name can be a manifest rename (for
                # example xz -> liblzma). The exact fingerprint hash still
                # identifies the compiled edge. Binding below independently
                # verifies its real event/target and resolved alias/package.
                matches = self.hash_index.get(hash_value, [])
            need(len(matches) == 1, f"unclosed/ambiguous compiled edge {dependency} in {fp}")
            record["edges"][dependency] = self.load(matches[0])
        return record

    def stable(self) -> None:
        for record in self.records.values():
            need(digest(Path(record["fingerprint"])) == record["fingerprint_sha256"], "fingerprint changed during check")
            need(digest(Path(record["artifact"])) == record["artifact_sha256"], "artifact changed during check")

def edge(record: dict, name: str) -> dict:
    need(name in record["edges"], f"missing compiled {name} edge")
    return record["edges"][name]

def constructor_source(package: dict, root: Path, locks: list[tuple[str, dict]]) -> dict:
    name, version = package["name"], package["version"]
    need(name in PINS and version == PINS[name], f"unadmitted constructor version/name: {name}")
    if name == "arrow-avro":
        expected_manifest = root / "third_party/arrow-avro/Cargo.toml"
        need(Path(package["manifest_path"]).resolve() == expected_manifest, "unselected ArrowAvro constructor source")
        source, checksum = None, None
        expected_id = f"path+{expected_manifest.parent.as_uri()}#{version}"
    else:
        source, checksum = REGISTRY_SOURCE, REGISTRY_CHECKSUMS[name]
        expected_id = f"{source}#{name}@{version}"
    need(package.get("source") == source and package["id"] == expected_id, f"unreviewed constructor source: {name}")
    identities = []
    for label, lock in locks:
        records = [p for p in lock["package"] if p["name"] == name and p["version"] == version]
        need(len(records) == 1, f"missing/ambiguous {label} constructor lock record: {name}")
        record = records[0]
        need(record.get("source") == source, f"unreviewed {label} constructor lock source: {name}")
        need(record.get("checksum") == checksum, f"unreviewed {label} constructor checksum: {name}")
        identities.append({"lock": label, "name": name, "version": version, "source": source, "checksum": checksum})
    return {"package_id": package["id"], "name": name, "version": version, "source": source, "checksum": checksum, "lock_records": identities}

def metadata_check(metadata: dict, root: Path, native: bool, *, build_manifest: Path | None = None) -> dict:
    iceberg = iceberg_profile(root, build_manifest)
    if build_manifest is not None:
        need(Path(metadata["workspace_root"]).resolve() == build_manifest.resolve().parent,
             "metadata belongs to another accepting workspace")
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    need(len(packages) == len(metadata["packages"]) and len(nodes) == len(metadata["resolve"]["nodes"]), "ambiguous metadata package/node identity")
    ocfs = [p for p in packages.values() if Path(p["manifest_path"]).resolve() == root / "crates/prisena-ocf/Cargo.toml"]
    need(len(ocfs) == 1, "actual metadata must resolve this selected OCF source")
    def dependency(package: dict, name: str) -> dict:
        ids = [d["pkg"] for d in nodes[package["id"]]["deps"] if d["name"] == name]
        need(len(ids) == 1, f"missing/ambiguous resolved {name} dependency")
        return packages[ids[0]]
    ocf = ocfs[0]
    avro = dependency(ocf, "arrow_avro")
    need(Path(avro["manifest_path"]).resolve() == root / "third_party/arrow-avro/Cargo.toml", "unselected ArrowAvro source")
    own_json=dependency(ocf,"serde_json")
    array=dependency(ocf,"arrow_array");buffer=dependency(array,"arrow_buffer")
    need(buffer["id"]==dependency(avro,"arrow_buffer")["id"],"array/final reader resolve different ArrowBuffer identities")
    needed = [avro,array,buffer,dependency(ocf, "arrow_schema"),own_json,dependency(avro,"serde"),dependency(own_json,"serde_core")]
    index_ids=[d["pkg"]for d in nodes[own_json["id"]]["deps"]if d["name"]=="indexmap"]
    if index_ids:
        need(len(index_ids)==1,"ambiguous JSON indexmap")
        indexmap=packages[index_ids[0]];needed += [indexmap,dependency(indexmap,"hashbrown")]
    preflight_source = None
    if iceberg:
        accepting = [p for p in packages.values()
                     if Path(p["manifest_path"]).resolve() == build_manifest.resolve()]
        need(len(accepting) == 1 and accepting[0].get("source") is None,
             "actual metadata must resolve this local accepting package")
        need(dependency(accepting[0], "prisena_ocf")["id"] == ocf["id"],
             "accepting package resolves a different OCF identity")
        preflight = dependency(accepting[0], "prisena_json")
        need(preflight["id"] == dependency(ocf, "prisena_json")["id"],
             "accepting package/OCF resolve different JSON preflight identities")
        manifest = root / "crates/prisena-json/Cargo.toml"
        need(preflight["name"] == "prisena-json" and preflight["version"] == "0.1.0"
             and preflight.get("source") is None
             and Path(preflight["manifest_path"]).resolve() == manifest
             and preflight["id"] == f"path+{manifest.parent.as_uri()}#0.1.0",
             "unselected local JSON preflight constructor source")
        need(not node_features(nodes[preflight["id"]]),
             "unadmitted local JSON preflight features")
        preflight_source = {"package_id": preflight["id"], "name": preflight["name"],
                            "version": preflight["version"], "source": preflight.get("source"),
                            "manifest_path": str(manifest), "features": []}
        indexmap = dependency(own_json, "indexmap")
        need(indexmap["id"] == dependency(avro, "indexmap")["id"],
             "reader/JSON resolve different IndexMap identities")
        check_iceberg_features({
            "OCF": node_features(nodes[ocf["id"]]),
            "ArrowAvro": node_features(nodes[avro["id"]]),
            "JSON": node_features(nodes[own_json["id"]]),
            "IndexMap": node_features(nodes[indexmap["id"]]),
            "ArrowBuffer": node_features(nodes[buffer["id"]]),
        }, native, phase="metadata")
    if native:
        direct = dependency(ocf, "flate2")
        final = dependency(avro, "flate2")
        need(direct["id"] == final["id"], "prepass/final reader resolve different flate2 identities")
        needed += [direct, dependency(direct, "zlib_rs")]
    # Only the OCF dependency closure and the reviewed constructor names are
    # admitted here; unrelated workspace dependencies do not acquire a new gate.
    pending, seen = [ocf["id"]], set()
    while pending:
        ident = pending.pop()
        if ident in seen:
            continue
        need(ident in packages and ident in nodes, "incomplete resolved constructor closure")
        seen.add(ident)
        pending.extend(d["pkg"] for d in nodes[ident]["deps"])
    constructors = {p["id"]: p for p in needed}
    constructors.update({ident: packages[ident] for ident in seen if packages[ident]["name"] in PINS})
    locks = [("reviewed root", tomllib.loads((root / "Cargo.lock").read_text())),
             ("accepting", tomllib.loads((Path(metadata["workspace_root"]) / "Cargo.lock").read_text()))]
    sources = {ident: constructor_source(package, root, locks) for ident, package in sorted(constructors.items())}
    result = {"ocf":ocf["id"],"arrow_avro":avro["id"],"native":native,"constructor_packages":list(sources),"constructor_sources":sources}
    if iceberg:
        result["json_preflight_source"] = preflight_source
        result["iceberg_checks_feature_context"] = "metadata"
    return result

def compiled_check(ocf: dict, graph: Artifacts, native: bool, *, root: Path | None = None, build_manifest: Path | None = None) -> dict:
    iceberg = iceberg_profile(root, build_manifest)
    need(ocf["value"].get("compile_kind")==0,"only the audited default native target is admitted")
    features = node_features(ocf["value"])
    own_allowed={"default","checked-records","complete-records","complete-native-deflate","deflate","snappy","zstd","bzip2","xz"}
    need(features<=own_allowed,"unadmitted OCF feature")
    need("complete-records" in features, "selected OCF artifact has no Complete API")
    if native:
        need("complete-native-deflate" in features, "native profile not explicitly compiled")
    avro = edge(ocf, "arrow_avro")
    array_buffer=edge(edge(ocf,"arrow_array"),"arrow_buffer")
    need(array_buffer["artifact"]==edge(avro,"arrow_buffer")["artifact"],"array/final reader use different ArrowBuffer instances")
    need(node_features(avro["value"]) <= AVRO_FEATURES, "unadmitted ArrowAvro extension/type feature")
    own_json, avro_json = edge(ocf, "serde_json"), edge(avro, "serde_json")
    need(own_json["artifact"] == avro_json["artifact"], "schema Value layouts come from different serde_json instances")
    indexmap = None
    if iceberg:
        indexmap = edge(own_json, "indexmap")
        need(indexmap["artifact"] == edge(avro, "indexmap")["artifact"],
             "reader/JSON use different compiled IndexMap instances")
        check_iceberg_features({
            "OCF": features,
            "ArrowAvro": node_features(avro["value"]),
            "JSON": node_features(own_json["value"]),
            "IndexMap": node_features(indexmap["value"]),
            "ArrowBuffer": node_features(array_buffer["value"]),
        }, native, phase="compiled")
    else:
        need(node_features(own_json["value"]) <= JSON_FEATURES, "unadmitted JSON Number/Map feature")
    for record in graph.records.values():
        name = Path(record["fingerprint"]).stem.removeprefix("lib-")
        if name == "arrow_buffer":
            need(not node_features(record["value"]), "ArrowBuffer pool/private layout is unadmitted")
        allowed={"serde":{"alloc","default","derive","rc","serde_derive","std"},"serde_core":{"alloc","default","rc","result","std"},"indexmap":{"default","std"}}
        if iceberg and record is indexmap:
            # Only this already correlated JSON/reader instance gets the exact
            # new cohort; no other instance or legacy consumer is broadened.
            continue
        if name in allowed:need(node_features(record["value"])<=allowed[name],f"unadmitted {name} constructor feature")
    result = {"ocf_features": sorted(features), "arrow_avro_features": sorted(node_features(avro["value"])), "serde_json_features": sorted(node_features(own_json["value"]))}
    if iceberg:
        result["iceberg_checks_features"] = {
            "phase": "compiled",
            "indexmap": sorted(node_features(indexmap["value"])),
            "accepting_manifest": str(build_manifest.resolve()),
        }
    if native:
        need("deflate" in node_features(avro["value"]),"final reader Deflate code is absent")
        direct, final = edge(ocf, "flate2"), edge(avro, "flate2")
        need(direct["artifact"] == final["artifact"], "prepass and final reader use different compiled backends")
        flate = node_features(direct["value"])
        need(flate <= FLATE_FEATURES and {"zlib-rs", "any_zlib"} <= flate, "native source proof excludes miniz-only/C/unknown backends")
        zlib = edge(direct, "zlib_rs")
        need(node_features(zlib["value"]) == {"rust-allocator", "std"}, "unadmitted native allocator/state features")
        result.update({"flate2_features": sorted(flate), "zlib_rs_features": sorted(node_features(zlib["value"])), "shared_flate2_artifact": direct["artifact"]})
    return result

def bind_compiler_artifacts(messages:Path,metadata:dict,graph:Artifacts,ocf:dict,stamp:dict,selected:dict)->list[dict]:
    """Associate every real dependency artifact with this build's Cargo identity.

    Metadata describes resolution; it cannot prove what produced an rlib. This
    separate association is mandatory, including reused dependencies' fresh bit.
    """
    need(messages.stat().st_mtime_ns>=stamp["created_ns"],"compiler messages predate source stamp")
    packages={p["id"]:p for p in metadata["packages"]}
    events={}
    aliases={}
    for line in messages.read_text().splitlines():
        try:event=json.loads(line)
        except ValueError:continue
        if event.get("reason")!="compiler-artifact":continue
        emitted=[Path(filename).resolve() for filename in event.get("filenames",[])]
        paths={str(path) for path in emitted if path.suffix in {".rlib",".dylib"}}
        for metadata_file in [path for path in emitted if path.suffix==".rmeta"]:
            artifact=metadata_file.with_suffix(".rlib")
            if str(artifact) in paths:
                continue
            # A selected Cargo library emits the unhashed output alias plus
            # the exact hashed metadata path. Associate only that sibling,
            # using byte identity with this event's emitted rlib, never a glob.
            if not any(path.suffix==".rlib" for path in emitted):
                continue
            need(metadata_file.is_file() and artifact.is_file(),"missing emitted metadata/exact sibling rlib")
            matching=[path for path in emitted if path.suffix==".rlib" and path.is_file() and digest(path)==digest(artifact)]
            need(len(matching)==1,"emitted rlib alias differs from exact metadata sibling")
            aliases[str(artifact)]={"emitted_rlib":str(matching[0]),"emitted_rlib_sha256":digest(matching[0]),"emitted_metadata":str(metadata_file),"emitted_metadata_sha256":digest(metadata_file)}
            paths.add(str(artifact))
        for path in paths:
            events.setdefault(path,[]).append(event)
    bound=[]
    package_by_artifact={}
    resolve={n["id"]:n for n in metadata["resolve"]["nodes"]}
    for record in graph.records.values():
        hits=events.get(record["artifact"],[])
        need(len(hits)==1,f"missing/ambiguous same-round compiler artifact: {record['artifact']}")
        event=hits[0];pkg=packages.get(event["package_id"])
        need(pkg is not None,"compiled package_id is outside supplied actual resolution")
        target=event["target"];src=Path(target["src_path"]).resolve()
        need(any(Path(t["src_path"]).resolve()==src and t["name"]==target["name"] for t in pkg["targets"]),"compiled target source differs from resolved package")
        need(target["name"]==Path(record["fingerprint"]).stem.removeprefix("lib-"),"compiled target name differs from fingerprint")
        need(set(event["features"])==node_features(record["value"]),"compiler features differ from fingerprint")
        if pkg["name"] in PINS:
            need(event["package_id"] in selected.get("constructor_sources",{}), f"compiled constructor source was not authenticated: {pkg['name']}")
        package_by_artifact[record["artifact"]]=event["package_id"]
        if record is ocf:
            need(event["package_id"]==selected["ocf"],"compiled OCF package differs from selected resolution/source")
            need(not event["fresh"],"OCF must be ordinarily recompiled from this source stamp")
            need(src==Path(stamp["root"])/"crates/prisena-ocf/src/lib.rs","OCF artifact belongs to another source tree")
        bound.append({"package_id":event["package_id"],"manifest_path":pkg["manifest_path"],"target_src_path":str(src),"target":target["name"],"filenames":event["filenames"],"fresh":event["fresh"],"profile":event["profile"],"artifact":record["artifact"],"artifact_sha256":record["artifact_sha256"],"fingerprint":record["fingerprint"],"fingerprint_sha256":record["fingerprint_sha256"]})
        if record["artifact"] in aliases:
            bound[-1]["cargo_output_alias"]=aliases[record["artifact"]]
    reader=edge(ocf,"arrow_avro")
    need(package_by_artifact[reader["artifact"]]==selected["arrow_avro"],"compiled reader package differs from selected source")
    need(any(b["artifact"]==reader["artifact"] and Path(b["target_src_path"])==Path(stamp["root"])/"third_party/arrow-avro/src/lib.rs" for b in bound),"compiled reader target belongs to another tree")
    for record in graph.records.values():
        parent=package_by_artifact[record["artifact"]]
        need(parent in resolve,"compiled parent absent from resolved graph")
        for name,child in record["edges"].items():
            actual=package_by_artifact[child["artifact"]]
            declared={d["pkg"] for d in resolve[parent]["deps"] if d["name"]==name}
            need(actual in declared,f"compiled dependency edge differs from resolved identity: {name}")
    for alias in aliases.values():
        need(digest(Path(alias["emitted_rlib"]))==alias["emitted_rlib_sha256"] and digest(Path(alias["emitted_metadata"]))==alias["emitted_metadata_sha256"],"emitted Cargo output changed during check")
    return bound

def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["stamp", "check"])
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--manifest-path",type=Path,required=True,help="actual accepting workspace Cargo.toml")
    parser.add_argument("--reader-archive",type=Path,help="exact published arrow-avro59.3.0 .crate for source stamp")
    parser.add_argument("--source-stamp", type=Path)
    parser.add_argument("--metadata-json", type=Path)
    parser.add_argument("--ocf-fingerprint", type=Path)
    parser.add_argument("--rustc-version", type=Path)
    parser.add_argument("--compiler-messages",type=Path)
    parser.add_argument("--mode", choices=["null", "native-deflate"], default="null")
    args = parser.parse_args()
    root = args.root.resolve()
    build_manifest=args.manifest_path.resolve()
    need(build_manifest.name=="Cargo.toml" and build_manifest.with_name("Cargo.lock").is_file(),"accepting workspace manifest and lock are required")
    accepting_workspace(root, build_manifest)
    sources = source_inputs(root,build_manifest)
    if args.command == "stamp":
        need(args.reader_archive is not None,"source stamp requires the exact published reader archive")
        reader=verify_reader(root,args.reader_archive)
        args.output.write_text(json.dumps({"root": str(root), "created_ns": time.time_ns(), "build_manifest":str(build_manifest),"build_lock":str(build_manifest.with_name("Cargo.lock")),"reader_inventory":reader,"sources": sources}, indent=2) + "\n")
        print("Complete OCF source stamp written; no build/cohort acceptance")
        return
    need(all([args.source_stamp, args.metadata_json, args.ocf_fingerprint, args.rustc_version,args.compiler_messages]), "all actual source/build/metadata/version inputs are required")
    stamp = json.loads(args.source_stamp.read_text())
    need(verify_reader(root,Path(stamp["reader_inventory"]["archive"]))==stamp["reader_inventory"],"reader inventory/archive differs from source stamp")
    need(stamp["root"] == str(root) and stamp["sources"] == sources, "compiled source stamp is stale")
    need(sys.platform == "darwin" and platform.machine() == "arm64", "only the audited native target is supported")
    version = args.rustc_version.read_text()
    need("rustc 1.98.1" in version and "48a229ceaefd4985c50990b14116b6d856af0985" in version, "unadmitted compiler layout source")
    need(args.ocf_fingerprint.stat().st_mtime_ns >= stamp["created_ns"], "fingerprint predates the frozen compilation source")
    need(stamp["build_manifest"]==str(build_manifest),"accepting workspace differs from compilation stamp")
    input_hashes={str(p):digest(p) for p in [args.metadata_json,args.compiler_messages,args.rustc_version,args.source_stamp]}
    metadata_input=json.loads(args.metadata_json.read_text())
    need(Path(metadata_input["workspace_root"]).resolve()==build_manifest.parent,"metadata belongs to another accepting workspace")
    metadata = metadata_check(metadata_input, root, args.mode == "native-deflate", build_manifest=build_manifest)
    graph = Artifacts(args.ocf_fingerprint.resolve())
    ocf = graph.load(args.ocf_fingerprint.resolve())
    compiled = compiled_check(ocf, graph, args.mode == "native-deflate", root=root, build_manifest=build_manifest)
    bound=bind_compiler_artifacts(args.compiler_messages,metadata_input,graph,ocf,stamp,metadata)
    graph.stable()
    need(source_inputs(root,build_manifest) == sources, "source changed during actual-cohort check")
    need(input_hashes=={p:digest(Path(p)) for p in input_hashes},"cohort input changed during check")
    records = [{k: v for k, v in r.items() if k != "edges"} for r in graph.records.values()]
    proof = {"scope": "actual compiled Complete OCF cohort only; no source/format/row authority", "source_stamp": stamp, "metadata": metadata, "compiled": compiled, "artifacts": records,"compiler_artifacts":bound,"input_hashes":input_hashes}
    args.output.write_text(json.dumps(proof, indent=2) + "\n")
    print(f"Complete OCF {args.mode} cohort accepted: {len(records)} actual artifacts")

if __name__ == "__main__":
    try:
        main()
    except (Refusal, KeyError, ValueError, OSError) as error:
        print(f"Complete OCF cohort refused: {error}", file=sys.stderr)
        raise SystemExit(1)
