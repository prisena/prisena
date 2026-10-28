from pathlib import Path
import ctypes as C,json,subprocess,hashlib,re,collections
P=Path(__file__).parent
root=Path(subprocess.check_output(['/Users/xunixhuang/.rustup/toolchains/1.98.1-aarch64-apple-darwin/bin/rustc','--print','sysroot'],text=True).strip());L=C.CDLL(str(root/'lib/libLLVM.dylib')); V=C.c_void_p;U=C.c_uint;Z=C.c_size_t

def bind(n,args,ret):
 f=getattr(L,n);f.argtypes=args;f.restype=ret;return f
ctxnew=bind('LLVMContextCreate',[],V);read=bind('LLVMCreateMemoryBufferWithContentsOfFile',[C.c_char_p,C.POINTER(V),C.POINTER(V)],C.c_int);parseir=bind('LLVMParseIRInContext',[V,V,C.POINTER(V),C.POINTER(V)],C.c_int);parsebc=bind('LLVMParseBitcodeInContext2',[V,V,C.POINTER(V)],C.c_int)
firstfn=bind('LLVMGetFirstFunction',[V],V);nextfn=bind('LLVMGetNextFunction',[V],V);isdecl=bind('LLVMIsDeclaration',[V],C.c_int);nameget=bind('LLVMGetValueName2',[V,C.POINTER(Z)],V);getlayout=bind('LLVMGetModuleDataLayout',[V],V);size=bind('LLVMABISizeOfType',[V,V],C.c_ulonglong);align=bind('LLVMABIAlignmentOfType',[V,V],U);typeof=bind('LLVMTypeOf',[V],V);sized=bind('LLVMTypeIsSized',[V],C.c_int);kind=bind('LLVMGetTypeKind',[V],C.c_int)
firstbb=bind('LLVMGetFirstBasicBlock',[V],V);nextbb=bind('LLVMGetNextBasicBlock',[V],V);firstins=bind('LLVMGetFirstInstruction',[V],V);nextins=bind('LLVMGetNextInstruction',[V],V);opcode=bind('LLVMGetInstructionOpcode',[V],C.c_int);countparams=bind('LLVMCountParams',[V],U);getparam=bind('LLVMGetParam',[V,U],V);functype=bind('LLVMGlobalGetValueType',[V],V);returntype=bind('LLVMGetReturnType',[V],V)
allocatype=bind('LLVMGetAllocatedType',[V],V);oper=bind('LLVMGetOperand',[V,U],V);isint=bind('LLVMIsAConstantInt',[V],V);intval=bind('LLVMConstIntGetZExtValue',[V],C.c_ulonglong);getalign=bind('LLVMGetAlignment',[V],U)
attrcount=bind('LLVMGetAttributeCountAtIndex',[V,U],U);attrsget=bind('LLVMGetAttributesAtIndex',[V,U,C.POINTER(V)],None);istypeattr=bind('LLVMIsTypeAttribute',[V],C.c_int);attrtype=bind('LLVMGetTypeAttributeValue',[V],V)
printval=bind('LLVMPrintValueToString',[V],V);printtype=bind('LLVMPrintTypeToString',[V],V);disposemsg=bind('LLVMDisposeMessage',[V],None)

def textval(v,type=False):
 q=(printtype if type else printval)(v);s=C.string_at(q).decode();disposemsg(q);return s

def nm(v):
 n=Z();q=nameget(v,C.byref(n));return C.string_at(q,n.value).decode()

def chain(first,nxt,parent):
 x=first(parent)
 while x:yield x;x=nxt(x)

base=json.loads((P/'census.json').read_text());selected=collections.defaultdict(set)
for row in base:selected[row['module']].add(row['symbol'])
inputs=[Path(x)for x in selected]+[P/'sysroot-alloc-0.bc',P/'sysroot-core-0.bc']
records=[];rows=[];calls=[]
for p in inputs:
 buf=V();msg=V();assert read(str(p).encode(),C.byref(buf),C.byref(msg))==0
 context=ctxnew();module=V();e=parsebc(context,buf,C.byref(module))if p.suffix=='.bc'else parseir(context,buf,C.byref(module),C.byref(msg));assert e==0
 dl=getlayout(module)
 for f in chain(firstfn,nextfn,module):
  if isdecl(f):continue
  symbol=nm(f)
  # All definitions intentionally cover helpers inlined into non-std parents.
  allocas=[];ssa=[];args=[];pointees=[];direct=[];indirect=[];unknown=[]
  for j in range(countparams(f)):
   a=getparam(f,j);t=typeof(a);assert sized(t);n=size(dl,t);al=align(dl,t);args.append({'name':nm(a),'bytes':n,'charge':max(16,n+al-1)})
   k=attrcount(f,j+1);aa=(V*k)();attrsget(f,j+1,aa)
   for at in aa:
    if istypeattr(at):
     t=attrtype(at);assert sized(t);n=size(dl,t);al=align(dl,t);pointees.append({'parameter':j,'bytes':n,'align':al,'charge':n+al-1,'type':textval(t,True)})
  for bb in chain(firstbb,nextbb,f):
   for ins in chain(firstins,nextins,bb):
    op=opcode(ins);ty=typeof(ins)
    if kind(ty)!=0:
     assert sized(ty),(symbol,textval(ins));n=size(dl,ty);al=align(dl,ty);ssa.append({'name':nm(ins),'bytes':n,'charge':max(16,n+al-1)})
    if op==26: # LLVMAlloca
     ty=allocatype(ins);assert sized(ty);count=oper(ins,0);assert isint(count),(symbol,textval(ins));n=size(dl,ty)*intval(count);al=getalign(ins)or align(dl,ty);allocas.append({'name':nm(ins),'bytes':n,'align':al,'charge':n+al-1})
    if op in [45,5,67]: # Call, Invoke, CallBr
     st=textval(ins);target=re.search(r'\b(?:call|invoke|callbr) [^\n]*?@([^ (]+)\(',st)
     if target:direct.append(target.group(1))
     elif ' asm 'not in st:indirect.append(st.splitlines()[0])
  rt=returntype(functype(f));rn=size(dl,rt)if kind(rt)!=0 else 0;ra=align(dl,rt)if kind(rt)!=0 else 1
  charge=sum(x['charge']for x in allocas+ssa+args+pointees)+max(16,rn+ra-1)
  rows.append({'module':str(p),'symbol':symbol,'charge':charge,'allocas':allocas,'SSAValues':len(ssa),'SSACharge':sum(x['charge']for x in ssa),'maxSSABytes':max([x['bytes']for x in ssa]or[0]),'arguments':args,'pointees':pointees,'returnCharge':max(16,rn+ra-1),'directCalls':direct,'indirectCalls':indirect})
 records.append({'path':str(p),'sha256':hashlib.sha256(p.read_bytes()).hexdigest(),'bytes':p.stat().st_size})
summary={'sources':records,'definitions':len(rows),'aggregateCharge':sum(x['charge']for x in rows),'allocationBackingBytes':sum(a['bytes']for x in rows for a in x['allocas']),'maxSSABytes':max(x['maxSSABytes']for x in rows),'perModule':{str(p):{'definitions':sum(x['module']==str(p)for x in rows),'charge':sum(x['charge']for x in rows if x['module']==str(p))}for p in inputs}}
(P/'all-functions-census.json').write_text(json.dumps(rows,indent=2)+'\n');(P/'all-functions-summary.json').write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary,indent=2))
