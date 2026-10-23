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
        return a,Graph,metadata,events,path,{'root':str(root),'created_ns':0},{'ocf':oid,'arrow_avro':bid}
    def test_event_identity_source_and_resolved_edges_are_required(self):
        import json,tempfile
        for mutate,reason in[(None,None),('wrong_package','compiled OCF package differs'),('wrong_reader_package','compiled reader package differs'),('wrong_edge','compiled dependency edge differs'),('wrong_source','OCF artifact belongs'),('reused_ocf','OCF must be ordinarily recompiled')]:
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

if __name__=='__main__':unittest.main()
