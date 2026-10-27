import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.SequenceInputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HexFormat;
import org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssFrames;
import org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssLimits;
import org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssReadInput;

/** Pure public byte/protobuf consumers; no provider mocks or authentication. */
public final class FramingChecks {
  private static final byte[] MINIMAL = hex("001c51120a0c0a080a060a0010001800120010001800");
  private static final byte[] BODY = Arrays.copyOfRange(MINIMAL,4,MINIMAL.length);
  private static final PrisenaGssLimits V1 = PrisenaGssLimits.firstCohort();
  private static int groups;
  private FramingChecks() {}
  @FunctionalInterface private interface Checked { void run() throws Exception; }
  private static void check(boolean value, String message) { if (!value) throw new AssertionError(message); }
  private static void refused(Checked operation) throws Exception {
    boolean rejected=false;
    try { operation.run(); } catch (IOException expected) { rejected=true; }
    check(rejected,"expected terminal wire refusal");
  }
  private static byte[] hex(String text) { return HexFormat.of().parseHex(text); }
  private static byte[] join(byte[]... parts) throws IOException {
    var out=new ByteArrayOutputStream(); for (byte[] p:parts) out.write(p); return out.toByteArray();
  }
  private static byte[] varint(int value) {
    var out=new ByteArrayOutputStream();
    while (value>=128) { out.write((value&127)|128); value>>>=7; }
    out.write(value);return out.toByteArray();
  }
  private static byte[] delimited(byte[] body) throws IOException { return join(varint(body.length),body); }
  private static byte[] request(byte[] body) throws IOException { return join(hex("001c51"),delimited(body)); }
  private static PrisenaGssReadInput reader(byte[] input) { return reader(input,V1); }
  private static PrisenaGssReadInput reader(byte[] input, PrisenaGssLimits limits) {
    return new PrisenaGssReadInput(new ByteArrayInputStream(input),limits);
  }
  private static PrisenaGssLimits limits(long... v) {
    return new PrisenaGssLimits(v[0],v[1],v[2],v[3],v[4],v[5],v[6],v[7],v[8]);
  }
  private static long[] ceilings() { return new long[]{65536,262144,8,10000,65536,65536,65536,4096,16}; }
  private static PrisenaGssLimits lower(int field, int value) { long[] v=ceilings();v[field]=value;return limits(v); }
  private static byte[] repeated(byte[] unit,int count) throws IOException {
    var out=new ByteArrayOutputStream(); for(int i=0;i<count;i++)out.write(unit);return out.toByteArray();
  }
  private static byte[] padded(byte[] base,int target) throws IOException {
    // An opaque unknown LEN field pads a schema-valid message without adding tags per byte.
    for(int size=target-base.length-3;size>=0;size--) {
      if(base.length+2+varint(size).length+size==target) {
        return join(base,hex("fa01"),varint(size),new byte[size]);
      }
    }
    throw new AssertionError("fixture padding");
  }
  private static PrisenaGssFrames frames(byte[] input,ByteArrayOutputStream out,PrisenaGssLimits limits) {
    return new PrisenaGssFrames(new ByteArrayInputStream(input),out,limits);
  }

  private static void literals() throws Exception {
    var input=reader(MINIMAL);var p=input.readReadBlock().orElseThrow();
    check(p.getOffset()==0 && p.getLen()==0 && p.getSendChecksums(),"minimal default business fields");
    check(p.getHeader().getClientName().isEmpty(),"empty client literal");
    check(p.getHeader().getBaseHeader().getBlock().getPoolId().isEmpty(),"empty pool literal");
    check(!p.getHeader().getBaseHeader().hasToken(),"optional token absent");
    check(input.readReadBlock().isEmpty() && input.readReadBlock().isEmpty(),"stable clean EOF");
    var q=reader(hex("001c51140a0e0a090a070a01701007180912016310031805")).readReadBlock().orElseThrow();
    check(q.getHeader().getClientName().equals("c") && q.getOffset()==3 && q.getLen()==5,"nonzero read fields");
    var block=q.getHeader().getBaseHeader().getBlock();
    check(block.getPoolId().equals("p") && block.getBlockId()==7 && block.getGenerationStamp()==9,"block fields");
    // Separate duplicate header fragments merge under real proto2 semantics.
    byte[] merged=hex("0a0a0a080a060a00100018000a02120010001800");
    check(reader(request(merged)).readReadBlock().isPresent(),"partial duplicate messages merge");
    byte[] caching=hex("2a0d080110ffffffffffffffffff01");
    var cached=reader(request(join(BODY,caching))).readReadBlock().orElseThrow().getCachingStrategy();
    check(cached.getDropBehind() && cached.getReadahead()==-1,"legitimate negative int64 encoding");
    check(reader(hex("020806")).readClientReadStatus().getStatus().getNumber()==6,"CHECKSUM_OK ack literal");
    check(reader(hex("020800")).readClientReadStatus().getStatus().getNumber()==0,"SUCCESS ack literal");
    groups++;
  }

  private static void logicalFraming() throws Exception {
    for(int length=1;length<MINIMAL.length;length++) {
      var partial=reader(Arrays.copyOf(MINIMAL,length));
      refused(partial::readReadBlock);refused(partial::readReadBlock);
    }
    check(reader(new byte[0]).readReadBlock().isEmpty(),"empty idle input");
    for(byte[] bad:new byte[][]{hex("011c5100"),hex("001b5100"),hex("001c5000"),hex("001c7f00"),hex("001cff00")}) {
      var bytes=new ByteArrayInputStream(bad);var input=new PrisenaGssReadInput(bytes,V1);
      refused(input::readReadBlock);check(bytes.available()>=1,"non-read refused before body prefix");
    }
    for(byte[] bad:new byte[][]{hex("001c51808080808000"),hex("001c51ffffffff10"),hex("001c5100")}) refused(reader(bad)::readReadBlock);
    for(byte[] ack:new byte[][]{new byte[0],hex("80"),hex("0208"),hex("00"),hex("02087f")}) {
      var input=reader(ack);refused(input::readClientReadStatus);refused(input::readClientReadStatus);
    }
    groups++;
  }

  private static void logicalByteCaps() throws Exception {
    check(reader(request(padded(BODY,65536))).readReadBlock().isPresent(),"exact request cap");
    var bytes=new ByteArrayInputStream(request(new byte[65537]));
    refused(new PrisenaGssReadInput(bytes,V1)::readReadBlock);
    check(bytes.available()==65537,"request +1 refused before body read");
    check(reader(delimited(padded(hex("0800"),65536))).readClientReadStatus().hasStatus(),"exact ack cap");
    var ack=new ByteArrayInputStream(delimited(new byte[65537]));
    refused(new PrisenaGssReadInput(ack,V1)::readClientReadStatus);
    check(ack.available()==65537,"ack +1 refused before body read");
    check(reader(hex("020800"),lower(6,2)).readClientReadStatus().hasStatus(),"lower message cap exact");
    refused(reader(MINIMAL,lower(6,17))::readReadBlock);
    groups++;
  }

  private static void tags() throws Exception {
    // The independent minimal literal has nine encountered tags, including nested ones.
    check(reader(MINIMAL,lower(7,9)).readReadBlock().isPresent(),"nested cumulative nine tags");
    refused(reader(MINIMAL,lower(7,8))::readReadBlock);
    check(reader(request(join(BODY,repeated(hex("f80100"),4087)))).readReadBlock().isPresent(),"exact4096 tags");
    refused(reader(request(join(BODY,repeated(hex("f80100"),4088))))::readReadBlock);
    byte[] group=join(BODY,hex("fb01fc01"));
    check(reader(request(group),lower(7,11)).readReadBlock().isPresent(),"START/END each count");
    refused(reader(request(group),lower(7,10))::readReadBlock);
    // Bad-looking bytes in an unknown LEN stay opaque. Known embedded bytes are scanned.
    check(reader(request(join(BODY,hex("fa010100")))).readReadBlock().isPresent(),"unknown LEN opaque");
    refused(reader(request(join(BODY,hex("2a0100"))))::readReadBlock);
    groups++;
  }

  private static void shapesAndDepth() throws Exception {
    check(reader(request(join(repeated(hex("fb01"),15),repeated(hex("fc01"),15),BODY))).readReadBlock().isPresent(),"root1 plus15 groups exact16");
    refused(reader(request(join(repeated(hex("fb01"),16),repeated(hex("fc01"),16),BODY)))::readReadBlock);
    for(byte[] bad:new byte[][]{hex("00"),hex("fe01"),hex("ff01"),hex("fb01f401"),hex("fc01"),hex("fb01"),hex("fa0105ff"),hex("f9010000"),hex("fd0100"),hex("f80180808080808080808002"),hex("ffffffff10")}) {
      refused(reader(request(join(BODY,bad)))::readReadBlock);
    }
    check(reader(request(join(BODY,hex("f9010000000000000000fd0100000000")))).readReadBlock().isPresent(),"unknown fixed64/fixed32");
    // A known field with another wire type is bounded unknown data, not guessed as a message.
    refused(reader(request(hex("080010001800")))::readReadBlock);
    check(reader(hex("020800"),lower(8,1)).readClientReadStatus().hasStatus(),"root-only depth1");
    refused(reader(MINIMAL,lower(8,3))::readReadBlock);
    groups++;
  }

  private static void consecutiveStreams() throws Exception {
    byte[] wire=join(MINIMAL,hex("020806"),MINIMAL,hex("020800"));
    ArrayList<InputStream> parts=new ArrayList<>();
    for(byte b:wire) parts.add(new ByteArrayInputStream(new byte[]{b}));
    var sequence=new SequenceInputStream(Collections.enumeration(parts));
    var input=new PrisenaGssReadInput(sequence,V1);
    check(input.readReadBlock().isPresent(),"fragmented request1");
    check(input.readClientReadStatus().getStatus().getNumber()==6,"fragmented ack1");
    check(input.readReadBlock().isPresent(),"fragmented reused request2");
    check(input.readClientReadStatus().getStatus().getNumber()==0,"fragmented ack2");
    check(input.readReadBlock().isEmpty(),"fragmented clean EOF");
    groups++;
  }

  private static void configurations() throws Exception {
    for(int i=0;i<9;i++) {
      for(long bad:new long[]{0,-1,ceilings()[i]+1,Long.MAX_VALUE,Long.MIN_VALUE}) {
        long[] values=ceilings();values[i]=bad;boolean rejected=false;
        try { limits(values); } catch(IllegalArgumentException expected) { rejected=true; }
        check(rejected,"invalid immutable limit refused before narrowing");
      }
      long[] minimum=ceilings();minimum[i]=1;limits(minimum);
    }
    long remaining=frames(new byte[0],new ByteArrayOutputStream(),V1).handshakeDeadlineNanos()-System.nanoTime();
    check(remaining>0 && remaining<=10000000000L,"real monotonic deadline metadata only");
    groups++;
  }

  private static void controls() throws Exception {
    var out=new ByteArrayOutputStream();var f=frames(hex("050800120141"),out,V1);
    var control=f.readControl();check(control.getStatus().getNumber()==0 && control.getPayload().byteAt(0)==65,"literal control");
    f.writeControl(new byte[]{65});check(Arrays.equals(out.toByteArray(),hex("050800120141")),"literal control output");
    var fail=new ByteArrayOutputStream();frames(new byte[0],fail,V1).writeFailure();
    check(Arrays.equals(fail.toByteArray(),join(hex("1908021a15"),"GSS handshake refused".getBytes(java.nio.charset.StandardCharsets.US_ASCII))),"fixed failure envelope");
    for(byte[] bad:new byte[][]{hex("00"),hex("020802"),hex("0408002200"),hex("0408002a00"),hex("0408003000"),hex("808080808000"),hex("05080012")}) {
      var frame=frames(bad,new ByteArrayOutputStream(),V1);refused(frame::readControl);refused(frame::readProtectedRecord);
    }
    byte[] max=join(hex("080012"),varint(65530),new byte[65530]);check(max.length==65536,"control fixture exact");
    check(frames(delimited(max),new ByteArrayOutputStream(),V1).readControl().getPayload().size()==65530,"control exact cap");
    var tooLong=new ByteArrayInputStream(delimited(new byte[65537]));
    refused(new PrisenaGssFrames(tooLong,new ByteArrayOutputStream(),V1)::readControl);
    check(tooLong.available()==65537,"control +1 before body read");
    var exactOut=new ByteArrayOutputStream();frames(new byte[0],exactOut,V1).writeControl(new byte[65530]);
    check(exactOut.size()==65539,"outbound envelope exact cap plus prefix");
    var excessOut=new ByteArrayOutputStream();var excess=frames(new byte[0],excessOut,V1);
    refused(()->excess.writeControl(new byte[65531]));check(excessOut.size()==0,"outbound +1 before prefix write");
    var tinyOut=new ByteArrayOutputStream();refused(frames(new byte[0],tinyOut,lower(0,24))::writeFailure);
    check(tinyOut.size()==0,"failure budget checked before prefix write");
    groups++;
  }

  private static void sharedHandshakeBudget() throws Exception {
    byte[] payload=new byte[65530];byte[] envelope=join(hex("080012"),varint(payload.length),payload);
    var out=new ByteArrayOutputStream();var f=frames(join(delimited(envelope),delimited(envelope)),out,V1);
    f.readControl();f.writeControl(payload);f.readControl();f.writeControl(payload);
    int before=out.size();refused(()->f.writeControl(new byte[0]));check(out.size()==before,"shared inbound/outbound exact aggregate");
    var plusOut=new ByteArrayOutputStream();var plus=frames(new byte[0],plusOut,V1);
    plus.writeControl(payload);plus.writeControl(payload);plus.writeControl(payload);plus.writeControl(new byte[65526]);
    int used=plusOut.size();refused(()->plus.writeControl(new byte[1]));
    check(plusOut.size()==used,"aggregate +1 refuses entire next envelope");
    var eval=frames(new byte[0],new ByteArrayOutputStream(),V1);
    for(int i=0;i<8;i++)eval.beginEvaluation();refused(eval::beginEvaluation);refused(()->eval.writeControl(new byte[0]));
    var noBody=new ByteArrayInputStream(hex("050800120141"));
    refused(new PrisenaGssFrames(noBody,new ByteArrayOutputStream(),lower(1,4))::readControl);
    check(noBody.available()==5,"aggregate refusal before body read");
    groups++;
  }

  private static void records() throws Exception {
    var out=new ByteArrayOutputStream();var f=frames(hex("00000003040506000000020708"),out,V1);
    check(Arrays.equals(f.readProtectedRecord(),new byte[]{4,5,6}),"record1 literal");
    check(Arrays.equals(f.readProtectedRecord(),new byte[]{7,8}),"back-to-back record2");
    f.writeProtectedRecord(new byte[]{7,8});check(Arrays.equals(out.toByteArray(),hex("000000020708")),"record output literal");
    byte[] exact=new byte[65536];var big=frames(join(hex("00010000"),exact),new ByteArrayOutputStream(),V1);
    check(big.readProtectedRecord().length==65536,"encoded exact cap");big.checkDecodedRecord(exact);
    big.checkDecodedRecord(new byte[0]); // Empty decoded data can occur; zero encoded records are refused.
    for(byte[] bad:new byte[][]{hex("00000000"),hex("80000000"),hex("ffffffff"),hex("0000"),hex("0000000201")}) {
      var broken=frames(bad,new ByteArrayOutputStream(),V1);refused(broken::readProtectedRecord);refused(broken::readControl);
    }
    var huge=new ByteArrayInputStream(join(hex("00010001"),new byte[65537]));
    refused(new PrisenaGssFrames(huge,new ByteArrayOutputStream(),V1)::readProtectedRecord);
    check(huge.available()==65537,"encoded +1 before body read");
    var over=new ByteArrayOutputStream();var output=frames(new byte[0],over,V1);
    refused(()->output.writeProtectedRecord(new byte[65537]));check(over.size()==0,"encoded output +1 before prefix");
    var empty=new ByteArrayOutputStream();refused(()->frames(new byte[0],empty,V1).writeProtectedRecord(new byte[0]));
    var decoded=frames(new byte[0],new ByteArrayOutputStream(),V1);refused(()->decoded.checkDecodedRecord(new byte[65537]));
    var smaller=frames(hex("000000020102"),new ByteArrayOutputStream(),lower(4,2));check(smaller.readProtectedRecord().length==2,"lower encoded cap exact");
    refused(()->frames(new byte[0],new ByteArrayOutputStream(),lower(5,1)).checkDecodedRecord(new byte[2]));
    groups++;
  }

  private static String json(String s) { return "\""+s.replace("\\","\\\\").replace("\"","\\\"")+"\""; }
  private static void metadata(Path output) throws Exception {
    String[] names={
      "org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssReadInput",
      "org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssFrames",
      "org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssLimits",
      "org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos$OpReadBlockProto",
      "org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos$ClientReadStatusProto",
      "org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos$DataTransferEncryptorMessageProto",
      "org.apache.hadoop.thirdparty.protobuf.CodedInputStream",
      "org.apache.hadoop.hdfs.protocol.datatransfer.sasl.SaslParticipant",
      "org.apache.hadoop.hdfs.protocol.datatransfer.sasl.SaslDataTransferServer"};
    var text=new StringBuilder("{\n  \"classLookupInitialize\":false,\n  \"classes\":[\n");
    for(int i=0;i<names.length;i++) {
      Class<?> c=Class.forName(names[i],false,FramingChecks.class.getClassLoader());
      String resource=names[i].replace('.','/')+".class";
      var url=c.getClassLoader().getResource(resource);check(url!=null,"actual class resource");
      String origin=c.getProtectionDomain().getCodeSource().getLocation().toString();
      boolean own=names[i].contains(".prisena.");
      String jar=names[i].contains("thirdparty.protobuf") ? "hadoop-shaded-protobuf_3_25-1.5.0.jar" :
          names[i].endsWith("SaslDataTransferServer") ? "hadoop-hdfs-3.5.0.jar" : "hadoop-hdfs-client-3.5.0.jar";
      check(own ? origin.equals("file:/owned-output/classes/") : origin.endsWith("/"+jar),"stock/generated class origin");
      byte[] bytes;try(var stream=url.openStream()) { bytes=stream.readNBytes(8388609); }
      check(bytes.length>0 && bytes.length<=8388608,"class metadata read cap");
      String digest=HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));
      if(i>0)text.append(",\n");
      text.append("    {\"name\":").append(json(names[i])).append(",\"resource\":").append(json(url.toString()))
          .append(",\"origin\":").append(json(origin)).append(",\"sha256\":").append(json(digest)).append('}');
    }
    text.append("\n  ]\n}\n");Files.writeString(output,text);groups++;
  }

  public static void main(String[] args) throws Exception {
    literals();logicalFraming();logicalByteCaps();tags();shapesAndDepth();consecutiveStreams();
    configurations();controls();sharedHandshakeBudget();records();
    metadata(Path.of(args[0]));
    System.out.println("FRAMING_CHECKS groups="+groups+" passed=true pureByteProtobuf=true authentication=false");
  }
}
