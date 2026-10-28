from pathlib import Path
import subprocess,struct,ctypes,hashlib,json
P=Path(__file__).parent
root=Path(subprocess.check_output(['rustc','--print','sysroot'],text=True).strip())
lib=ctypes.CDLL(str(root/'lib/libLLVM.dylib'))
Ptr=ctypes.c_void_p
lib.LLVMContextCreate.restype=Ptr
lib.LLVMCreateMemoryBufferWithContentsOfFile.argtypes=[ctypes.c_char_p,ctypes.POINTER(Ptr),ctypes.POINTER(Ptr)];lib.LLVMCreateMemoryBufferWithContentsOfFile.restype=ctypes.c_int
lib.LLVMParseBitcodeInContext2.argtypes=[Ptr,Ptr,ctypes.POINTER(Ptr)];lib.LLVMParseBitcodeInContext2.restype=ctypes.c_int
lib.LLVMPrintModuleToString.argtypes=[Ptr];lib.LLVMPrintModuleToString.restype=Ptr
lib.LLVMDisposeMessage.argtypes=[Ptr]
records=[]
for crate in ['alloc','core']:
    arc=next((root/'lib/rustlib/aarch64-apple-darwin/lib').glob('lib'+crate+'-*.rlib'))
    members=subprocess.check_output(['ar','t',str(arc)],text=True).splitlines();objs=[x for x in members if x.endswith('.o')]
    for i,member in enumerate(objs):
        obj=subprocess.check_output(['ar','p',str(arc),member]);assert obj[:4]==b'\xcf\xfa\xed\xfe'
        _,_,_,_,ncmds,_,_,_=struct.unpack_from('<IIIIIIII',obj);off=32;section=None
        for j in range(ncmds):
            cmd,sz=struct.unpack_from('<II',obj,off)
            if cmd==0x19:
                nsects=struct.unpack_from('<I',obj,off+64)[0]
                for k in range(nsects):
                    so=off+72+k*80;sect=obj[so:so+16].rstrip(b'\0');seg=obj[so+16:so+32].rstrip(b'\0')
                    if (seg,sect)==(b'__LLVM',b'__bitcode'):
                        length=struct.unpack_from('<Q',obj,so+40)[0];start=struct.unpack_from('<I',obj,so+48)[0];section=obj[start:start+length]
            off+=sz
        assert section is not None
        bc=P/f'sysroot-{crate}-{i}.bc';bc.write_bytes(section)
        buf=Ptr();msg=Ptr();assert lib.LLVMCreateMemoryBufferWithContentsOfFile(str(bc).encode(),ctypes.byref(buf),ctypes.byref(msg))==0
        ctx=lib.LLVMContextCreate();mod=Ptr();assert lib.LLVMParseBitcodeInContext2(ctx,buf,ctypes.byref(mod))==0
        text=lib.LLVMPrintModuleToString(mod);ir=ctypes.string_at(text);lib.LLVMDisposeMessage(text)
        ll=P/f'sysroot-{crate}-{i}.ll';ll.write_bytes(ir)
        records.append({'crate':crate,'archive':str(arc),'archiveSha256':hashlib.sha256(arc.read_bytes()).hexdigest(),'member':member,'objectBytes':len(obj),'objectSha256':hashlib.sha256(obj).hexdigest(),'bitcode':str(bc),'bitcodeBytes':len(section),'bitcodeSha256':hashlib.sha256(section).hexdigest(),'llvm':str(ll),'llvmBytes':len(ir),'llvmSha256':hashlib.sha256(ir).hexdigest()})
(P/'sysroot-inputs.json').write_text(json.dumps({'rustc':subprocess.check_output(['rustc','-vV'],text=True),'llvmLibrary':str(root/'lib/libLLVM.dylib'),'llvmLibrarySha256':hashlib.sha256((root/'lib/libLLVM.dylib').read_bytes()).hexdigest(),'records':records},indent=2)+'\n')
print(json.dumps(records,indent=2))
