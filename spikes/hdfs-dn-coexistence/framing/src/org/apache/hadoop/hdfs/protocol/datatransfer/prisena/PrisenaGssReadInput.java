package org.apache.hadoop.hdfs.protocol.datatransfer.prisena;

import java.io.IOException;
import java.io.InputStream;
import java.util.Objects;
import java.util.Optional;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.ClientReadStatusProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.OpReadBlockProto;
import org.apache.hadoop.thirdparty.protobuf.CodedInputStream;

/** GSS-only logical request/ack reader; no authentication or stock dispatch. */
public final class PrisenaGssReadInput {
  private final InputStream input;
  private final PrisenaGssLimits limits;
  private boolean failed;
  private boolean ended;

  public PrisenaGssReadInput(InputStream input, PrisenaGssLimits limits) {
    this.input = Objects.requireNonNull(input, "input");
    this.limits = Objects.requireNonNull(limits, "limits");
  }

  /** Clean EOF is allowed only before the next version's first byte. */
  public Optional<OpReadBlockProto> readReadBlock() throws IOException {
    requireLive();
    if (ended) return Optional.empty();
    try {
      int first = input.read();
      if (first == -1) { ended = true; return Optional.empty(); }
      if (first != 0 || PrisenaGssWire.required(input) != 28
          || PrisenaGssWire.required(input) != 81) {
        throw new IOException("GSS operation refused");
      }
      CodedInputStream coded = message(PrisenaGssWire.Schema.READ);
      OpReadBlockProto proto = OpReadBlockProto.parseFrom(coded);
      if (!coded.isAtEnd()) throw new IOException("GSS request trailing bytes");
      return Optional.of(proto);
    } catch (IOException e) {
      failed = true;
      throw new IOException("GSS read framing refused");
    }
  }

  /** Actual trailing ack parse; its prefix/body may span protected records. */
  public ClientReadStatusProto readClientReadStatus() throws IOException {
    requireLive();
    if (ended) throw new IOException("GSS read input already ended");
    try {
      CodedInputStream coded = message(PrisenaGssWire.Schema.ACK);
      ClientReadStatusProto proto = ClientReadStatusProto.parseFrom(coded);
      if (!coded.isAtEnd()) throw new IOException("GSS ack trailing bytes");
      return proto;
    } catch (IOException e) {
      failed = true;
      throw new IOException("GSS ack framing refused");
    }
  }

  private void requireLive() throws IOException {
    if (failed) throw new IOException("GSS read input is terminal");
  }

  private CodedInputStream message(PrisenaGssWire.Schema schema) throws IOException {
    int length = PrisenaGssWire.length(input, limits.messageBytes());
    byte[] body = PrisenaGssWire.body(input, length);
    PrisenaGssWire.scan(body, schema, limits);
    CodedInputStream coded = CodedInputStream.newInstance(body);
    coded.setSizeLimit(limits.messageBytes());
    // The generated parser does not count the root message as recursion.
    coded.setRecursionLimit(limits.depth() - 1);
    return coded;
  }
}
