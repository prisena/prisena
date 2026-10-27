#!/usr/bin/env python3
"""Explicit metadata-build source overlays and public enum/resources; successful metadata case is never executed here."""
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import zipfile

SRC=Path('/input')
OUT=Path('/work')
HOST_OUT=Path('/owned-output')
JAVA=Path('/opt/java/openjdk/bin')
MODULE_FILES={
 'java.security.jgss':'sun/security/jgss/krb5/Krb5Context.java',
 'jdk.security.jgss':'com/sun/security/jgss/InquireType.java'}
EXPECTED_CLASSES={
 'java.security.jgss/'+ 'sun/security/jgss/krb5/'+n+'.class' for n in
 ['Krb5Context','Krb5Context$1','Krb5Context$2','Krb5Context$3','Krb5Context$KerberosSessionKey']}
EXPECTED_CLASSES.add('jdk.security.jgss/com/sun/security/jgss/InquireType.class')
commands=[]
PRISTINE_CONTEXT_SHA='035837d2f9f6040113bc4403d94ae0f7802b6d8c738f116078b2a6030e54bb64'
REVIEWED_BASELINE_SHA='036263ddded48e52a8e2e8867a9b6f6bfd127e41c90123734fe7d5e43e23c09e'

def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def save(name,value):
 data=(json.dumps(value,indent=2)+'\n').encode()
 if len(data)>1048576:raise RuntimeError('bounded metadata receipt exceeded')
 (OUT/name).write_bytes(data)

def command(label,args):
 stdout=OUT/(label+'.stdout');stderr=OUT/(label+'.stderr')
 with stdout.open('wb') as o,stderr.open('wb') as e:
  result=subprocess.run(args,stdout=o,stderr=e,timeout=45,
    env={'PATH':'/usr/bin:/bin','LANG':'C.UTF-8','HOME':'/tmp/metadata-home'})
 for q in [stdout,stderr]:
  if q.stat().st_size>1048576:raise RuntimeError('per-command diagnostic ceiling exceeded')
 rec={'label':label,'arguments':args,'exitCode':result.returncode,
      'stdoutBytes':stdout.stat().st_size,'stderrBytes':stderr.stat().st_size,
      'stdoutSha256':sha(stdout),'stderrSha256':sha(stderr)}
 commands.append(rec)
 return rec

def files(root):
 result={}
 for q in sorted(root.rglob('*')):
  if q.is_symlink():raise RuntimeError('artifact symlink refused')
  if q.is_file():
   st=q.stat();result[str(q.relative_to(root))]={'sha256':sha(q),'bytes':st.st_size,'mode':oct(stat.S_IMODE(st.st_mode))}
 return result

def class_files(root):
 result=files(root)
 if set(result)!=EXPECTED_CLASSES:raise RuntimeError('exact six-class overlay set differs from prediction')
 return result

def inventory():
 cohort=json.loads((SRC/'cohort.json').read_text());tools={}
 for name,expected in cohort['toolsSha256'].items():
  actual=sha(Path(name))
  if actual!=expected:raise RuntimeError('pinned tool identity differs')
  tools[name]=actual
 if sha(Path('/opt/java/openjdk/lib/modules'))!=cohort['javaModulesSha256']:raise RuntimeError('module image differs')
 if sha(Path('/opt/java/openjdk/release'))!=cohort['javaReleaseSha256']:raise RuntimeError('JDK release differs')
 legal={}
 for q in sorted(Path('/opt/java/openjdk/legal').rglob('*')):
  if q.is_file():
   legal[str(q)]={'sha256':sha(q),'bytes':q.stat().st_size,'mode':oct(stat.S_IMODE(q.lstat().st_mode)),
                  'symlink':os.readlink(q) if q.is_symlink() else None}
 source=files(SRC)
 if sum(v['bytes'] for v in source.values())>4194304:raise RuntimeError('input snapshot exceeds4MiB')
 declared=json.loads((SRC/'source-changes.json').read_text())
 if declared['selectedPrototypeSelector']!='PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1':
  raise RuntimeError('different prototype selector refused')
 if phase not in cohort.get('allowedBuildPhases',['control-red','enum-green']):
  raise RuntimeError('phase not admitted by this exact source/compiler cohort')
 if phase=='metadata-build':
  if not declared['metadataCaseImplemented'] or declared['stage']!='metadata-case-after-genuine-healthy-unavailable-red':
   raise RuntimeError('metadata-build requires its exact post-healthy-RED source stage')
  if declared.get('metadataCaseInsertion')!=cohort['reviewedMetadataCompilerException']['insertion']:
   raise RuntimeError('declared metadata insertion differs from reviewed compiler cohort')
 elif declared['metadataCaseImplemented']:
  raise RuntimeError('phase A forbids a metadata case')
 prepared=SRC/'prepared'
 allowed=set(declared['preparedSourceFiles'])|{'preparation-manifest.json'}
 if set(files(prepared))!=allowed:raise RuntimeError('prepared exact-source allowlist mismatch')
 for name,item in declared['preparedSourceFiles'].items():
  q=prepared/name
  if (sha(q),q.stat().st_size,oct(stat.S_IMODE(q.stat().st_mode)))!=(item['sha256'],item['bytes'],item['mode']):
   raise RuntimeError('prepared source bytes/mode differ')
 context=MODULE_FILES['java.security.jgss']
 if phase=='metadata-build':
  context_source_policy('control',prepared/'control'/'java.security.jgss'/context)
  context_source_policy('modified',prepared/'modified'/'java.security.jgss'/context)
  enum=prepared/'modified'/'jdk.security.jgss'/MODULE_FILES['jdk.security.jgss']
  if sha(enum)!=cohort['unchangedEnumDerivative']['sourceSha256']:
   raise RuntimeError('metadata-build must preserve the already-appended enum source')
 elif (prepared/'control'/'java.security.jgss'/context).read_bytes()!=(prepared/'modified'/'java.security.jgss'/context).read_bytes():
  raise RuntimeError('phase A forbids changing Krb5Context')
 return {'sourceFiles':source,'toolsSha256':tools,'javaModulesSha256':cohort['javaModulesSha256'],
         'javaReleaseSha256':cohort['javaReleaseSha256'],'jdkLegalFiles':legal,'classpathExternalJars':[]}

def context_source_policy(kind,source):
 cohort=json.loads((SRC/'cohort.json').read_text())
 actual=sha(source)
 if kind=='control' or phase!='metadata-build':
  if actual!=PRISTINE_CONTEXT_SHA:
   raise RuntimeError('pristine context diagnostic exception source differs')
  return {'sourceSha256':actual,'insertionLine':None,'addedLines':0}
 policy=cohort['reviewedMetadataCompilerException']
 if (policy['phase']!='metadata-build' or actual!=policy['sourceSha256']
     or policy['originalSourceSha256']!=PRISTINE_CONTEXT_SHA
     or policy['originalNormalizedTextSha256']!=REVIEWED_BASELINE_SHA
     or policy['requiredCompleteDiagnosticCount']!=138):
  raise RuntimeError('exact reviewed derivative diagnostic source/policy differs')
 mapping=policy['insertion']
 if (mapping['modulePath']!='java.security.jgss/'+MODULE_FILES['java.security.jgss']
     or mapping['originalLine']!=1483 or mapping['addedLines']!=31
     or mapping['originalSourceSha256']!=PRISTINE_CONTEXT_SHA
     or mapping['modifiedSourceSha256']!=actual):
  raise RuntimeError('exact reviewed derivative insertion mapping differs')
 original=SRC/'prepared'/'control'/'java.security.jgss'/MODULE_FILES['java.security.jgss']
 if sha(original)!=PRISTINE_CONTEXT_SHA:raise RuntimeError('exact pristine source control differs')
 original_bytes=original.read_bytes();derived=source.read_bytes()
 lines=derived.splitlines(keepends=True);start=mapping['originalLine']-1;count=mapping['addedLines']
 inserted=b''.join(lines[start:start+count]);prefix=b''.join(lines[:start]);suffix=b''.join(lines[start+count:])
 if (len(inserted)!=mapping['bytes'] or hashlib.sha256(inserted).hexdigest()!=mapping['sha256']
     or hashlib.sha256(prefix).hexdigest()!=mapping['originalPrefixSha256']
     or hashlib.sha256(suffix).hexdigest()!=mapping['originalSuffixSha256']
     or prefix+suffix!=original_bytes or inserted.count(b'\n')!=count):
  raise RuntimeError('removing exact reviewed insertion did not reproduce pristine source')
 return {'sourceSha256':actual,'insertionLine':mapping['originalLine'],'addedLines':count,
         'insertion':mapping,'exactInsertionRemovalRestoresPristine':True}

def context_diagnostics(kind,module_source,result):
 text=(OUT/(kind+'-java.security.jgss-compile.stderr')).read_text()
 source=module_source/MODULE_FILES['java.security.jgss']
 policy=context_source_policy(kind,source)
 prefix=str(source)
 pattern=re.compile(r'^'+re.escape(prefix)+r':(\d+): warning: (.+)$',re.MULTILINE)
 matches=list(pattern.finditer(text));summary=re.search(r'^(\d+) warnings\s*$',text,re.MULTILINE)
 if result['exitCode'] or result['stdoutBytes'] or len(matches)!=138 or not summary or int(summary.group(1))!=138:
  raise RuntimeError('full reviewed warning baseline count/status unknown or changed')
 if not text.startswith(prefix+':') or bool(text[summary.end():].strip()) or 'only showing the first' in text:
  raise RuntimeError('reviewed diagnostics truncated or contain trailing output')
 if re.search(r'^(?:Note:|error:|warning:)|: error:',text,re.MULTILINE):
  raise RuntimeError('unreviewed diagnostic category or error')
 source_lines=source.read_text().splitlines();items=[];mapped_items=[]
 def original_line(line):
  boundary=policy['insertionLine'];count=policy['addedLines']
  if boundary is None or line<boundary:return line
  if line<boundary+count:raise RuntimeError('new diagnostic in metadata insertion requires source-bound review')
  return line-count
 for index,match in enumerate(matches):
  message=match.group(2)
  if not re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$]* is internal proprietary API and may be removed in a future release',message):
   raise RuntimeError('new reviewed-source warning category')
  end=matches[index+1].start() if index+1<len(matches) else summary.start()
  lines=text[match.end():end].strip('\n').splitlines()
  if len(lines)!=2 or '^' not in lines[1] or lines[1].strip()!='^':
   raise RuntimeError('unexpected diagnostic source/caret shape')
  line=int(match.group(1))
  if line<1 or line>len(source_lines) or lines[0]!=source_lines[line-1]:
   raise RuntimeError('warning is not bound to exact actual source line')
  item={'line':line,'column':lines[1].index('^')+1,'message':message,'sourceLine':source_lines[line-1]}
  items.append(item);mapped_items.append({**item,'line':original_line(line)})
 normalized=text.replace(prefix,'PRISTINE_Krb5Context.java')
 mapped=pattern.sub(lambda m:prefix+':'+str(original_line(int(m.group(1))))+': warning: '+m.group(2),text)
 mapped=mapped.replace(prefix,'PRISTINE_Krb5Context.java')
 mapped_sha=hashlib.sha256(mapped.encode()).hexdigest()
 if mapped_sha!=REVIEWED_BASELINE_SHA:
  raise RuntimeError('mapped full diagnostic text differs from fixed reviewed pristine baseline')
 if kind=='modified':
  control=record['originalDiagnosticBaseline']
  if mapped!=control['normalizedText'] or mapped_items!=control['warnings']:
   raise RuntimeError('derivative changed original warning order/source/caret/message after exact line mapping')
 baseline={'module':'java.security.jgss','sourceSha256':sha(source),'warnings':items,'count':len(items),
           'normalizedText':normalized,'normalizedTextSha256':hashlib.sha256(normalized.encode()).hexdigest(),
           'stderrSha256':sha(OUT/(kind+'-java.security.jgss-compile.stderr')),
           'onlyReviewedInternalProprietaryCategory':True,'completeNoTruncation':True,
           'sourceDiagnosticPolicy':policy,'mappedOriginalWarnings':mapped_items,
           'mappedOriginalNormalizedText':mapped,'mappedOriginalNormalizedTextSha256':mapped_sha,
           'all138OriginalDiagnosticTuplesPreserved':True,'newDiagnosticsAccepted':False}
 save(kind+'-java.security.jgss-diagnostic-baseline.json',baseline)
 return baseline

def compile_overlay(kind):
 destination=OUT/kind;destination.mkdir()
 for module,source in MODULE_FILES.items():
  module_out=destination/module;module_out.mkdir()
  module_source=SRC/'prepared'/kind/module
  args=[str(JAVA/'javac'),'-J-Xmx384m','-source','17','-target','17',
    '--system','/opt/java/openjdk','-proc:none','-implicit:none','-encoding','UTF-8',
    '-g:source,lines','-Xlint:all',
    *(['-Xmaxwarns','1000'] if module=='java.security.jgss' else ['-Werror']),
    '--patch-module',module+'='+str(module_source),
    '-d',str(module_out),str(module_source/source)]
  result=command(kind+'-'+module+'-compile',args)
  if module=='java.security.jgss':
   baseline=context_diagnostics(kind,module_source,result)
   record['originalDiagnosticBaseline' if kind=='control' else 'modifiedDiagnosticBaseline']=baseline
  elif result['stderrBytes'] or result['stdoutBytes']:
   raise RuntimeError('unexplained enum compiler diagnostics')
  if result['exitCode']:
   record['compileBlockedVariant']=kind;record['compileBlockedModule']=module
   record['partialCompiledArtifacts']=files(destination)
   raise RuntimeError('unmodified-control compilation blocked' if kind=='control' else 'modified compilation blocked')
 return class_files(destination)

def probe(label,kind,require):
 destination=OUT/label;destination.mkdir()
 args=[str(JAVA/'java'),'-Xms16m','-Xmx128m','-XX:+ExitOnOutOfMemoryError',
       '-Xlog:class+load=info:file='+str(OUT/(label+'-class-load.log'))+':uptime,level,tags',
       '--add-modules','jdk.security.jgss']
 if kind:
  for module in MODULE_FILES:args+=['--patch-module',module+'='+str(OUT/kind/module)]
 args+=['-classpath',str(OUT/'consumer'),'MetadataPreconditions',
        'require-selector' if require else 'expect-absent',str(destination)]
 result=command(label,args)
 resources=files(destination)
 if set(resources)!=EXPECTED_CLASSES:raise RuntimeError('probe did not read exact six module resources')
 if kind:
  expected=class_files(OUT/kind)
  if resources!=expected:raise RuntimeError('observed module resource bytes differ from actual compiled overlay')
 text=(OUT/(label+'.stdout')).read_text()
 trace=(OUT/(label+'-class-load.log')).read_text()
 actual_enum_load=[line for line in trace.splitlines() if 'com.sun.security.jgss.InquireType source:' in line]
 if len(actual_enum_load)!=1:raise RuntimeError('actual enum load origin not observed exactly once')
 if kind and str(OUT/kind/'jdk.security.jgss') not in actual_enum_load[0]:raise RuntimeError('actual enum class did not load from overlay')
 if not kind and 'jrt:/jdk.security.jgss' not in actual_enum_load[0]:raise RuntimeError('unpatched enum origin is not installed module')
 forbidden=['sun.security.jgss.GSSManagerImpl source:','sun.security.jgss.krb5.Krb5Context source:',
            'com.sun.security.sasl.gsskerb.GssKrb5Server source:']
 if any(name in trace for name in forbidden):raise RuntimeError('phase-A probe unexpectedly loaded a GSS factory/context/server')
 return {'command':result,'resources':resources,'publicEnumNames':[s for s in text.splitlines() if s.startswith('ENUM\t')],
         'actualEnumClassLoad':actual_enum_load,'classLoadTraceSha256':sha(OUT/(label+'-class-load.log')),
         'contextResourcesReadNotContextConstruction':True}

phase=sys.argv[1]
record={'scope':('metadata-build source/compiler/enum-resource prototype; successful case compiled but not executed'
                 if phase=='metadata-build' else 'phase A selector-only JDK module prototype; no successful metadata/context path'),
 'phase':phase,'commands':commands,'providerOrContextConstructedByConsumer':False,
 'authenticationExecuted':False,'credentialApiExecuted':False,'gssSaslExecuted':False,
 'servicesStarted':False,'dataNetworkTrafficExecuted':False,'metadataCaseSuccessQualified':False,
 'sourceTemurinBinaryEquivalenceClaimed':False,'fullJdkSourceOrNativeClosureQualified':False,
 'metadataCaseCompiledButNotExecuted':False,
 'successfulMetadataRuntimeBranchExecuted':False,
 'passed':False,'expectedPublicSelectorRedObserved':False}
before=None
try:
 if phase not in ['control-red','enum-green','metadata-build']:raise RuntimeError('finite phase required')
 Path('/tmp/metadata-home').mkdir(mode=0o700)
 before=inventory();save('artifact-before.json',before)
 version=command('java-version',[str(JAVA/'java'),'-version'])
 if version['exitCode']:raise RuntimeError('exact Java version check failed')
 record['controlClassesBefore']=compile_overlay('control')
 consumer=OUT/'consumer';consumer.mkdir()
 compiled=command('consumer-compile',[str(JAVA/'javac'),'-J-Xmx128m','-source','17','-target','17',
   '--system','/opt/java/openjdk','--add-modules','jdk.security.jgss','-proc:none','-implicit:none',
   '-encoding','UTF-8','-g:source,lines','-Xlint:all','-Werror','-classpath',str(consumer),
   '-d',str(consumer),str(SRC/'tests/MetadataPreconditions.java')])
 if compiled['exitCode'] or compiled['stdoutBytes'] or compiled['stderrBytes']:
  raise RuntimeError('public consumer compilation failed or emitted unexplained diagnostics')
 record['consumerBefore']=files(consumer)
 if set(record['consumerBefore'])!={'MetadataPreconditions.class'}:raise RuntimeError('exact public consumer class allowlist')
 record['rawInstalled']=probe('raw-installed',None,False)
 if record['rawInstalled']['command']['exitCode']:raise RuntimeError('raw installed public baseline failed')
 record['originalControl']=probe('original-control','control',True)
 negative=record['originalControl']['command']
 witness=(OUT/'original-control.stderr').read_text()
 record['expectedPublicSelectorRedObserved']=negative['exitCode']!=0 and 'required public selector missing in actual InquireType' in witness
 if not record['expectedPublicSelectorRedObserved']:raise RuntimeError('genuine original-control missing-selector red not observed')
 record['controlClassesAfter']=class_files(OUT/'control')
 if record['controlClassesBefore']!=record['controlClassesAfter']:raise RuntimeError('control class bytes changed')
 if phase=='control-red':
  record['stoppedAtGenuinePublicRed']=True
 else:
  record['modifiedClassesBefore']=compile_overlay('modified')
  record['modified']=probe('modified-selector','modified',True)
  if record['modified']['command']['exitCode']:raise RuntimeError('modified public selector still missing or invalid')
  record['modifiedClassesAfter']=class_files(OUT/'modified')
  if record['modifiedClassesBefore']!=record['modifiedClassesAfter']:raise RuntimeError('modified class bytes changed')
  if phase=='metadata-build':
   context_classes={n for n in EXPECTED_CLASSES if n.startswith('java.security.jgss/')}
   outer='java.security.jgss/sun/security/jgss/krb5/Krb5Context.class'
   if any(record['controlClassesBefore'][n]!=record['modifiedClassesBefore'][n] for n in context_classes-{outer}):
    raise RuntimeError('metadata insertion changed an original nested/anonymous context class')
   if record['controlClassesBefore'][outer]==record['modifiedClassesBefore'][outer]:
    raise RuntimeError('metadata derivative did not change the outer context class')
   enum='jdk.security.jgss/com/sun/security/jgss/InquireType.class'
   expected=json.loads((SRC/'cohort.json').read_text())['unchangedEnumDerivative']['classSha256']
   if record['modifiedClassesBefore'][enum]['sha256']!=expected:
    raise RuntimeError('already-appended enum class changed from source-bound phase-A artifact')
   record['metadataCaseCompiledButNotExecuted']=True
   record['metadataBuildClassChecks']={'exactSixClassSet':True,'fourNestedContextClassesUnchanged':True,
     'outerContextClassChanged':True,'alreadyAppendedEnumClassUnchanged':True}
  elif any(record['controlClassesBefore'][n]!=record['modifiedClassesBefore'][n] for n in EXPECTED_CLASSES if n.startswith('java.security.jgss/')):
   raise RuntimeError('unchanged phase-A context classes differ')
  record['productionJars']={}
  for module in MODULE_FILES:
   jar=OUT/(module+'-prototype.jar')
   packaged=command('package-'+module,[str(JAVA/'jar'),'--create','--file',str(jar),
     '--date=2026-10-27T00:00:00Z','-C',str(OUT/'modified'/module),'.'])
   if packaged['exitCode']:raise RuntimeError('overlay packaging failed')
   with zipfile.ZipFile(jar) as z:
    entries={n:hashlib.sha256(z.read(n)).hexdigest() for n in sorted(z.namelist()) if not n.endswith('/')}
   allowed={n.removeprefix(module+'/') for n in EXPECTED_CLASSES if n.startswith(module+'/')}|{'META-INF/MANIFEST.MF'}
   if set(entries)!=allowed:raise RuntimeError('overlay JAR exact class allowlist')
   record['productionJars'][module]={'sha256':sha(jar),'entries':entries}
   if phase=='metadata-build' and module=='jdk.security.jgss':
    expected=json.loads((SRC/'cohort.json').read_text())['unchangedEnumDerivative']['moduleJarSha256']
    if sha(jar)!=expected:raise RuntimeError('already-appended enum module JAR changed')
  record['passed']=True
 record['consumerAfter']=files(consumer)
 if record['consumerBefore']!=record['consumerAfter']:raise RuntimeError('public consumer class changed during probes')
except BaseException as error:
 record['failureType']=type(error).__name__;record['failure']=str(error);record['passed']=False
finally:
 try:
  after=inventory();save('artifact-after.json',after)
  record['artifactBeforeAfterEqual']=before is not None and before==after
  if not record['artifactBeforeAfterEqual']:record['passed']=False
 except BaseException as error:
  record['afterInventoryFailure']=type(error).__name__+': '+str(error);record['passed']=False
 try:
  output=files(OUT);total=sum(x['bytes'] for x in output.values())
  if total>62914560:raise RuntimeError('compiler spool exceeds60MiB')
  record['spoolArtifacts']=output;record['spoolBytes']=total
  for name in output:
   dest=HOST_OUT/name;dest.parent.mkdir(parents=True,exist_ok=True)
   shutil.copyfile(OUT/name,dest)
  if any(sha(HOST_OUT/n)!=x['sha256'] for n,x in output.items()):raise RuntimeError('copied output bytes differ')
  record['spoolCopiedToOwnedOutputStable']=True
 except BaseException as error:
  record['copyFailure']=type(error).__name__+': '+str(error);record['passed']=False
 data=(json.dumps(record,indent=2)+'\n').encode()
 if len(data)>1048576:raise RuntimeError('bounded final result exceeded')
 (HOST_OUT/'result.json').write_bytes(data)
print(json.dumps({'passed':record['passed'],'expectedPublicSelectorRedObserved':record['expectedPublicSelectorRedObserved'],
                  'failure':record.get('failure'),'phase':phase}))
sys.exit(0 if record['passed'] else 1)
