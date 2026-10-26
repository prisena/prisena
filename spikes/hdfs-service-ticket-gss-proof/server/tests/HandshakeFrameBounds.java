import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import org.apache.hadoop.hdfs.protocol.datatransfer.sasl.SaslDataTransferServer;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.DataTransferEncryptorMessageProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.DataTransferEncryptorMessageProto.DataTransferEncryptorStatus;
import org.apache.hadoop.thirdparty.protobuf.ByteString;

/** No credentials, network, DataNode construction, or production crypto. */
public final class HandshakeFrameBounds {
  private static Method admit;
  private static Method read;
  private static int checks;
  private HandshakeFrameBounds() { }

  private static void expectRefused(Method method, Object... arguments) throws Exception {
    try {
      method.invoke(null, arguments);
      throw new AssertionError("expected bounded refusal");
    } catch (InvocationTargetException error) {
      if (!(error.getCause() instanceof IOException)) {
        throw new AssertionError("not a contextual IO refusal", error.getCause());
      }
    }
    checks++;
  }

  private static byte[] delimiter(int length) {
    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
    do {
      int next = length & 0x7f;
      length >>>= 7;
      bytes.write(length == 0 ? next : next | 0x80);
    } while (length != 0);
    return bytes.toByteArray();
  }

  private static InputStream prefixOnly(byte[] prefix) {
    return new InputStream() {
      private int at;
      @Override public int read() {
        if (at == prefix.length) {
          throw new AssertionError("body read/allocation must not be reached");
        }
        return prefix[at++] & 0xff;
      }
    };
  }

  public static void main(String[] arguments) throws Exception {
    admit = SaslDataTransferServer.class.getDeclaredMethod("proofAdmitBytes", int.class, int[].class);
    read = SaslDataTransferServer.class.getDeclaredMethod("proofReadFrame", DataInputStream.class, int[].class);
    admit.setAccessible(true);
    read.setAccessible(true);
    int[] exact = {262144 - 65536 - 5};
    admit.invoke(null, 65536, exact);
    if (exact[0] != 262144) throw new AssertionError("exact aggregate not charged");
    checks++;
    expectRefused(admit, 65536, new int[] {262144 - 65536 - 4});
    expectRefused(admit, 0, new int[] {0});
    expectRefused(admit, 65537, new int[] {0});
    expectRefused(read, new DataInputStream(prefixOnly(delimiter(65537))), new int[] {0});
    expectRefused(read, new DataInputStream(prefixOnly(new byte[] {(byte)0x82, 0})), new int[] {0});
    expectRefused(read, new DataInputStream(prefixOnly(new byte[] {(byte)0xff,(byte)0xff,(byte)0xff,(byte)0xff,0x0f})), new int[] {0});
    DataTransferEncryptorMessageProto message = DataTransferEncryptorMessageProto.newBuilder()
        .setStatus(DataTransferEncryptorStatus.SUCCESS)
        .setPayload(ByteString.copyFrom(new byte[65530])).build();
    if (message.getSerializedSize() != 65536) throw new AssertionError("fixture not exact max frame");
    ByteArrayOutputStream frame = new ByteArrayOutputStream();
    message.writeDelimitedTo(frame);
    int[] total = {0};
    Object decoded = read.invoke(null, new DataInputStream(new ByteArrayInputStream(frame.toByteArray())), total);
    if (!message.equals(decoded) || total[0] != 65541) throw new AssertionError("max frame/account mismatch");
    checks++;
    System.out.println("HANDSHAKE_FRAME_BOUNDS checks=" + checks + " passed=true noNetwork=true");
  }
}
