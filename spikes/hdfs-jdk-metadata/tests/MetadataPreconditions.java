import com.sun.security.jgss.InquireType;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;

/** Public selector/module-resource consumer only; no GSS factory or context. */
public final class MetadataPreconditions {
  private static final String SELECTOR="PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1";
  private static final String[] ORIGINAL={"KRB5_GET_SESSION_KEY","KRB5_GET_SESSION_KEY_EX",
      "KRB5_GET_TKT_FLAGS","KRB5_GET_AUTHZ_DATA","KRB5_GET_AUTHTIME","KRB5_GET_KRB_CRED"};
  private MetadataPreconditions() {}
  private static void check(boolean value,String message) { if(!value)throw new AssertionError(message); }
  private static void resource(Module module,String name,Path output) throws IOException {
    byte[] bytes;
    try(var input=module.getResourceAsStream(name)) {
      if(input==null)throw new AssertionError("module class resource unavailable");
      bytes=input.readNBytes(1048577);
    }
    check(bytes.length>0 && bytes.length<=1048576,"bounded public module resource");
    Path target=output.resolve(module.getName()).resolve(name);
    Files.createDirectories(target.getParent());Files.write(target,bytes);
    System.out.println("RESOURCE\t"+module.getName()+"\t"+name+"\t"+bytes.length);
  }
  public static void main(String[] args) throws Exception {
    check(args.length==2,"explicit mode and owned output required");
    boolean requireSelector=args[0].equals("require-selector");
    check(requireSelector || args[0].equals("expect-absent"),"finite probe mode");
    InquireType[] actual=InquireType.values();
    check(actual.length==6 || actual.length==7,"finite original/append enum size");
    for(int i=0;i<ORIGINAL.length;i++)check(actual[i].name().equals(ORIGINAL[i]),"original enum names and order");
    boolean present=false;
    try { present=InquireType.valueOf(SELECTOR).name().equals(SELECTOR); }
    catch(IllegalArgumentException missing) { /* Actual absent public selector is the phase-A red. */ }
    if(present)check(actual.length==7 && actual[6].name().equals(SELECTOR),"selector appended only");
    else check(actual.length==6,"no unexpected added selector");
    Module extension=InquireType.class.getModule();
    check(extension.getName().equals("jdk.security.jgss"),"actual public enum module");
    String loader=InquireType.class.getClassLoader()==null?"bootstrap":InquireType.class.getClassLoader().getName();
    System.out.println("ENUM\t"+String.join(",",Arrays.stream(actual).map(Enum::name).toArray(String[]::new)));
    System.out.println("SELECTOR\t"+present);
    System.out.println("ENUM_MODULE\t"+extension.getName()+"\t"+loader);
    System.out.println("ENUM_RESOURCE\t"+InquireType.class.getResource("InquireType.class"));
    Path output=Path.of(args[1]);Files.createDirectories(output);
    resource(extension,"com/sun/security/jgss/InquireType.class",output);
    Module mechanism=ModuleLayer.boot().findModule("java.security.jgss").orElseThrow();
    for(String name:new String[]{"Krb5Context","Krb5Context$1","Krb5Context$2","Krb5Context$3","Krb5Context$KerberosSessionKey"}) {
      resource(mechanism,"sun/security/jgss/krb5/"+name+".class",output);
    }
    check(present==requireSelector,requireSelector?
        "required public selector missing in actual InquireType":"unmodified control unexpectedly contains selector");
    System.out.println("PUBLIC_ENUM_PRECONDITIONS passed=true mode="+args[0]+" contextInquiryExecuted=false");
  }
}
