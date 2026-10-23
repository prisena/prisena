#!/usr/bin/env python3
"""Unit refusals over synthetic graphs; never claims an actual build accepted."""
import importlib.util
from pathlib import Path
import unittest
import sys
sys.dont_write_bytecode=True
p=Path(__file__).with_name('check-ocf-complete-cohort.py');spec=importlib.util.spec_from_file_location('gate',p);g=importlib.util.module_from_spec(spec);spec.loader.exec_module(g)
def record(name,features=()):return {'artifact':name,'fingerprint':'lib-'+name+'.json','value':{'compile_kind':0,'features':list(features)},'edges':{}}
def base():
    ocf=record('ocf',['complete-records','complete-native-deflate']);avro=record('avro',['deflate']);json=record('serde_json',['default','std']);flate=record('flate',['any_impl','any_zlib','zlib-rs']);zlib=record('zlib',['rust-allocator','std']);buf=record('arrow_buffer')
    array=record('arrow_array');array['edges']={'arrow_buffer':buf};ocf['edges']={'arrow_avro':avro,'serde_json':json,'flate2':flate,'arrow_array':array};avro['edges']={'serde_json':json,'flate2':flate,'arrow_buffer':buf};flate['edges']={'zlib_rs':zlib}
    class Graph:records={str(i):r for i,r in enumerate([ocf,avro,json,flate,zlib,buf])}
    return ocf,Graph
class Refusals(unittest.TestCase):
    def test_synthetic_positive_does_not_mint_build_proof(self):o,a=base();self.assertEqual(g.compiled_check(o,a,True)['shared_flate2_artifact'],'flate')
    def test_each_unadmitted_compiled_feature_or_identity_is_refused(self):
        def other_backend(o,a):o['edges']['arrow_avro']['edges']['flate2']=record('another-flate',['any_zlib','zlib-rs'])
        def c_backend(o,a):o['edges']['flate2']['value']['features'].append('any_c_zlib')
        def miniz_only(o,a):o['edges']['flate2']['value']['features']=['rust_backend','miniz_oxide','any_impl']
        def c_allocator(o,a):o['edges']['flate2']['edges']['zlib_rs']['value']['features']=['std','c-allocator']
        def number(o,a):o['edges']['serde_json']['value']['features'].append('arbitrary_precision')
        def other_json(o,a):o['edges']['arrow_avro']['edges']['serde_json']=record('other-json')
        def buffer_pool(o,a):next(r for r in a.records.values()if r['artifact']=='arrow_buffer')['value']['features']=['pool']
        def avro_extension(o,a):o['edges']['arrow_avro']['value']['features'].append('canonical_extension_types')
        def absent(o,a):o['value']['features']=[]
        for mutate in[other_backend,c_backend,miniz_only,c_allocator,number,other_json,buffer_pool,avro_extension,absent]:
            with self.subTest(mutate=mutate.__name__):
                o,a=base();mutate(o,a)
                with self.assertRaises(g.Refusal):g.compiled_check(o,a,True)
class CompilerBinding(unittest.TestCase):
    def setup_round(self, directory):
        import json
        root=Path(directory).resolve();a=record('prisena_ocf',['complete-records']);b=record('arrow_avro');a['edges']={'arrow_avro':b}
        for item in[a,b]:item.update(artifact=str(root/(item['artifact']+'.rlib')),artifact_sha256='a',fingerprint_sha256='b')
        class Graph:records={'a':a,'b':b}
        oid='selected-ocf';bid='selected-reader';packages=[];events=[]
        for ident,name,version,base,item in[(oid,'prisena-ocf','0.1.0',root/'crates/prisena-ocf',a),(bid,'arrow-avro','59.3.0',root/'third_party/arrow-avro',b)]:
            src=str(base/'src/lib.rs');target={'name':name.replace('-','_'),'src_path':src}
            packages.append({'id':ident,'name':name,'version':version,'manifest_path':str(base/'Cargo.toml'),'targets':[target]})
            events.append({'reason':'compiler-artifact','package_id':ident,'target':target,'features':g.node_features(item['value']),'filenames':[item['artifact']],'fresh':False,'profile':{}})
            events[-1]['features']=sorted(events[-1]['features'])
        metadata={'packages':packages,'resolve':{'nodes':[{'id':oid,'deps':[{'name':'arrow_avro','pkg':bid}]},{'id':bid,'deps':[]}]}}
        path=root/'messages.json';path.write_text('\n'.join(json.dumps(e)for e in events))
        return a,Graph,metadata,events,path,{'root':str(root),'created_ns':0},{'ocf':oid,'arrow_avro':bid,'constructor_sources':{bid:{'name':'arrow-avro','version':'59.3.0'}}}
    def test_event_identity_source_and_resolved_edges_are_required(self):
        import json,tempfile
        for mutate,reason in[(None,None),('wrong_package','compiled OCF package differs'),('wrong_reader_package','compiled constructor source was not authenticated'),('wrong_edge','compiled dependency edge differs'),('wrong_source','OCF artifact belongs'),('reused_ocf','OCF must be ordinarily recompiled')]:
            with self.subTest(mutate=mutate),tempfile.TemporaryDirectory()as directory:
                a,graph,metadata,events,path,stamp,selected=self.setup_round(directory)
                if mutate in['wrong_package','wrong_reader_package']:
                    at=0 if mutate=='wrong_package'else 1;pkg=dict(metadata['packages'][at]);pkg['id']='unselected-copy';metadata['packages'].append(pkg);metadata['resolve']['nodes'].append({'id':'unselected-copy','deps':metadata['resolve']['nodes'][at]['deps']});events[at]['package_id']='unselected-copy'
                if mutate=='wrong_edge':metadata['resolve']['nodes'][0]['deps'][0]['pkg']='another-version'
                if mutate=='wrong_source':
                    events[0]['target']['src_path']=str(Path(directory)/'other-source.rs');metadata['packages'][0]['targets']=[events[0]['target']]
                if mutate=='reused_ocf':events[0]['fresh']=True
                path.write_text('\n'.join(json.dumps(e)for e in events))
                if reason:
                    with self.assertRaisesRegex(g.Refusal,reason):g.bind_compiler_artifacts(path,metadata,graph,a,stamp,selected)
                else:self.assertEqual(len(g.bind_compiler_artifacts(path,metadata,graph,a,stamp,selected)),2)
    def test_selected_output_alias_requires_exact_same_round_metadata_sibling(self):
        import json,tempfile
        for mismatch in[False,True]:
            with self.subTest(mismatch=mismatch),tempfile.TemporaryDirectory()as directory:
                a,graph,metadata,events,path,stamp,selected=self.setup_round(directory)
                root=Path(directory);deps=root/'deps';deps.mkdir()
                artifact=deps/'libprisena_ocf-exact.rlib';artifact.write_bytes(b'actual compiled bytes')
                emitted=root/'libprisena_ocf.rlib';emitted.write_bytes(b'other bytes'if mismatch else artifact.read_bytes())
                meta=artifact.with_suffix('.rmeta');meta.write_bytes(b'exact metadata')
                a['artifact']=str(artifact.resolve());events[0]['filenames']=[str(emitted),str(meta)]
                path.write_text('\n'.join(json.dumps(e)for e in events))
                if mismatch:
                    with self.assertRaisesRegex(g.Refusal,'emitted rlib alias differs'):g.bind_compiler_artifacts(path,metadata,graph,a,stamp,selected)
                else:
                    proof=g.bind_compiler_artifacts(path,metadata,graph,a,stamp,selected)
                    self.assertEqual(proof[0]['cargo_output_alias']['emitted_rlib_sha256'],g.digest(artifact))

class FingerprintAliases(unittest.TestCase):
    def test_exact_dependency_hash_closes_renames_but_refuses_ambiguity(self):
        import json,tempfile
        for duplicate in[False,True]:
            with self.subTest(duplicate=duplicate),tempfile.TemporaryDirectory()as directory:
                debug=Path(directory)/'debug';deps=debug/'deps';deps.mkdir(parents=True)
                def library(name,suffix,marker,dependencies):
                    folder=debug/'.fingerprint'/(name+'-'+suffix);folder.mkdir(parents=True)
                    fp=folder/('lib-'+name+'.json')
                    fp.write_text(json.dumps({'rustc':17329007180185699724,'rustflags':[],'deps':dependencies}))
                    fp.with_suffix('').write_text(marker)
                    (deps/('lib'+name+'-'+suffix+'.rlib')).write_bytes(name.encode())
                    return fp
                child=library('actual_library','01','0200000000000000',[])
                parent=library('parent','02','0300000000000000',[[0,'renamed_dependency',False,2]])
                if duplicate:library('other_library','03','0200000000000000',[])
                graph=g.Artifacts(parent)
                if duplicate:
                    with self.assertRaisesRegex(g.Refusal,'unclosed/ambiguous compiled edge'):graph.load(parent)
                else:self.assertEqual(graph.load(parent)['edges']['renamed_dependency']['fingerprint'],str(child.resolve()))


# Independent fixtures for the reviewed root-lock registry identities. No actual
# dependency build or registry cache is used by these synthetic refusal controls.
TEST_REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
TEST_CONSTRUCTORS = {'arrow-array': ('59.3.0', '1e5f6adeffdf587d7a31db5d2266189624b526730cd3627f9ff9fedae97ad584'), 'arrow-buffer': ('59.3.0', '097d193003ce7995d5d087089069ec2a6e0187faf5a6f8c9f38af2645d987182'), 'arrow-data': ('59.3.0', '9ba2f832eaeca24b8f26143dba750e42ee4ab51cf7d65e701ca9607cfda9f358'), 'arrow-schema': ('59.3.0', '10fab8d4563491417ba801fab29d205104d20d4bdf37bda6cd1cf425cff598cd'), 'bytes': ('1.12.1', 'fc652a48c352aef3ea3aed32080501cf3ef6ed5da78602a020c991775b0aff04'), 'serde_json': ('1.0.151', 'c841b55ecdae098c80dcae9cf767f6f8a0c2cdb3416bbef72181df4d0fe73f14'), 'serde': ('1.0.229', '4148590afebada386688f18773da617792bf2ef03ffc1e4cbd2b1d45b023e0ba'), 'serde_core': ('1.0.229', '67dca2c9c51e58a4791a4b1ed58308b39c64224d349a935ab5039aa360942a48'), 'indexmap': ('2.14.0', 'd466e9454f08e4a911e14806c24e16fba1b4c121d1ea474396f396069cf949d9'), 'hashbrown': ('0.17.1', 'ed5909b6e89a2db4456e54cd5f673791d7eca6732202bbf2a9cc504fe2f9b84a'), 'flate2': ('1.1.9', '843fba2746e448b37e26a819579957415c8cef339bf08564fe8b7ddbd959573c'), 'zlib-rs': ('0.6.6', 'b142a20ec14a91d5bc708c1dc21b080c550113d8aa77afa29635673a65dd02c5')}

def write_constructor_lock(path, records):
    path.parent.mkdir(parents=True, exist_ok=True)
    import json
    lines = ["version = 4"]
    for record in records:
        lines += ["", "[[package]]"]
        lines += [key + " = " + json.dumps(record[key]) for key in ["name", "version", "source", "checksum"] if record.get(key) is not None]
    path.write_text("\n".join(lines) + "\n")

def constructor_fixture(root):
    from copy import deepcopy
    root = root.resolve()
    packages = []
    for name, (version, checksum) in TEST_CONSTRUCTORS.items():
        packages.append({"id": f"{TEST_REGISTRY}#{name}@{version}", "name": name, "version": version, "source": TEST_REGISTRY, "manifest_path": str(root / "registry" / (name + "-" + version) / "Cargo.toml")})
    for name, version, folder in [("prisena-ocf", "0.1.0", "crates/prisena-ocf"), ("arrow-avro", "59.3.0", "third_party/arrow-avro")]:
        manifest = root / folder / "Cargo.toml"
        packages.append({"id": f"path+{manifest.parent.as_uri()}#{version}", "name": name, "version": version, "source": None, "manifest_path": str(manifest)})
    by_name = {p["name"]: p for p in packages}
    relationships = {
        "prisena-ocf": ["arrow-avro", "arrow-array", "arrow-schema", "serde_json", "flate2"],
        "arrow-avro": ["arrow-array", "arrow-buffer", "arrow-schema", "serde", "serde_json", "indexmap", "bytes", "flate2"],
        "arrow-array": ["arrow-buffer", "arrow-data", "arrow-schema", "hashbrown"],
        "arrow-data": ["arrow-buffer", "arrow-schema"], "arrow-buffer": ["bytes"],
        "serde": ["serde_core"], "serde_json": ["serde_core", "indexmap"],
        "indexmap": ["hashbrown"], "flate2": ["zlib-rs"],
    }
    nodes = [{"id": p["id"], "deps": [{"name": name.replace("-", "_"), "pkg": by_name[name]["id"]} for name in relationships.get(p["name"], [])]} for p in packages]
    records = [{"name": p["name"], "version": p["version"], **({"source": TEST_REGISTRY, "checksum": TEST_CONSTRUCTORS[p["name"]][1]} if p["name"] in TEST_CONSTRUCTORS else {})} for p in packages]
    accepting = root / "spikes/ocf-complete-consumer"
    write_constructor_lock(root / "Cargo.lock", records)
    write_constructor_lock(accepting / "Cargo.lock", records)
    return {"workspace_root": str(accepting), "packages": packages, "resolve": {"nodes": nodes}}, deepcopy(records)

def replace_metadata_identity(metadata, name, source, replacement_id):
    package = next(p for p in metadata["packages"] if p["name"] == name)
    previous = package["id"]
    package.update(source=source, id=replacement_id)
    for node in metadata["resolve"]["nodes"]:
        if node["id"] == previous:
            node["id"] = replacement_id
        for dependency in node["deps"]:
            if dependency["pkg"] == previous:
                dependency["pkg"] = replacement_id
    return package

class ConstructorSources(unittest.TestCase):
    def test_reviewed_registry_and_inventoried_reader_positive_control(self):
        import tempfile
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve(); metadata, _ = constructor_fixture(root)
            self.assertTrue(g.metadata_check(metadata, root, True)["native"])

    def test_every_reachable_reviewed_constructor_is_authenticated(self):
        import tempfile
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve(); metadata, _ = constructor_fixture(root)
            sources = g.metadata_check(metadata, root, True).get("constructor_sources", {})
            self.assertEqual({p["name"] for p in sources.values()}, set(TEST_CONSTRUCTORS) | {"arrow-avro"})

    def test_same_version_path_git_and_alternate_registry_replacements_refuse(self):
        import tempfile
        for name, (version, _) in TEST_CONSTRUCTORS.items():
            for kind in ["path", "git", "alternate-registry"]:
                with self.subTest(name=name, kind=kind), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory).resolve(); metadata, _ = constructor_fixture(root)
                    source = None if kind == "path" else ("git+https://example.invalid/replacement#deadbeef" if kind == "git" else "registry+https://example.invalid/index")
                    ident = f"path+{(root / 'replacement').as_uri()}#{name}@{version}" if source is None else f"{source}#{name}@{version}"
                    replace_metadata_identity(metadata, name, source, ident)
                    with self.assertRaises(g.Refusal): g.metadata_check(metadata, root, True)

    def test_root_and_accepting_lock_records_require_exact_checksum_source_and_uniqueness(self):
        import tempfile
        for name in TEST_CONSTRUCTORS:
            for owner in ["root", "accepting"]:
                for mutation in ["missing", "duplicate", "checksum", "source"]:
                    with self.subTest(name=name, owner=owner, mutation=mutation), tempfile.TemporaryDirectory() as directory:
                        root = Path(directory).resolve(); metadata, records = constructor_fixture(root)
                        index = next(i for i, p in enumerate(records) if p["name"] == name)
                        if mutation == "missing": records.pop(index)
                        elif mutation == "duplicate": records.append(dict(records[index]))
                        elif mutation == "checksum": records[index]["checksum"] = "0" * 64
                        else: records[index]["source"] = "registry+https://example.invalid/index"
                        lock = root / "Cargo.lock" if owner == "root" else Path(metadata["workspace_root"]) / "Cargo.lock"
                        write_constructor_lock(lock, records)
                        with self.assertRaises(g.Refusal): g.metadata_check(metadata, root, True)

    def test_reviewed_versions_and_inventoried_reader_source_are_required(self):
        import tempfile
        for name in list(TEST_CONSTRUCTORS) + ["arrow-avro"]:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve(); metadata, _ = constructor_fixture(root)
                next(p for p in metadata["packages"] if p["name"] == name)["version"] = "0.0.0"
                with self.assertRaises(g.Refusal): g.metadata_check(metadata, root, True)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve(); metadata, _ = constructor_fixture(root)
            replace_metadata_identity(metadata, "arrow-avro", "git+https://example.invalid/reader#deadbeef", "git+https://example.invalid/reader#deadbeef#arrow-avro@59.3.0")
            with self.assertRaises(g.Refusal): g.metadata_check(metadata, root, True)

    def test_renamed_second_constructor_copy_cannot_escape_known_edges(self):
        import tempfile
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve(); metadata, _ = constructor_fixture(root)
            second = dict(next(p for p in metadata["packages"] if p["name"] == "serde_json"))
            second.update(id=f"path+{(root / 'shadow').as_uri()}#serde_json@1.0.151", source=None)
            metadata["packages"].append(second)
            metadata["resolve"]["nodes"].append({"id": second["id"], "deps": []})
            parent = next(n for n in metadata["resolve"]["nodes"] if n["id"].endswith("#arrow-data@59.3.0"))
            parent["deps"].append({"name": "shadow_json", "pkg": second["id"]})
            with self.assertRaises(g.Refusal): g.metadata_check(metadata, root, True)

    def test_duplicate_metadata_identity_is_ambiguous(self):
        import tempfile
        for owner in ["packages", "nodes"]:
            with self.subTest(owner=owner), tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve(); metadata, _ = constructor_fixture(root)
                records = metadata["packages"] if owner == "packages" else metadata["resolve"]["nodes"]
                records.append(dict(records[0]))
                with self.assertRaises(g.Refusal): g.metadata_check(metadata, root, True)

if __name__=='__main__':unittest.main()
