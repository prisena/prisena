package org.apache.hadoop.hdfs.protocol.datatransfer.prisena;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Objects;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.DataTransferEncryptorMessageProto;
import org.apache.hadoop.thirdparty.protobuf.CodedInputStream;

/** Actual control/record wire framing; never wraps, unwraps or authenticates. */
public final class PrisenaGssFrames {
  private static final byte[] FAILURE = "GSS handshake refused".getBytes(StandardCharsets.US_ASCII);
  private final InputStream input;
  private final OutputStream output;
  private final PrisenaGssLimits limits;
  private final long deadlineNanos;
  private int controlBytesReserved;
  private int evaluationAdmissions;
  private boolean failed;

  public PrisenaGssFrames(InputStream input, OutputStream output, PrisenaGssLimits limits) {
    this.input = Objects.requireNonNull(input, "input");
    this.output = Objects.requireNonNull(output, "output");
    this.limits = Objects.requireNonNull(limits, "limits");
    deadlineNanos = System.nanoTime() + limits.deadlineMillis() * 1000000L;
  }

  /** Metadata for the future real peer controller; this does not interrupt I/O. */
  public long handshakeDeadlineNanos() { return deadlineNanos; }

  /** Admit before one future provider evaluation; no provider call happens here. */
  public void beginEvaluation() throws IOException {
    requireLive();
    if (evaluationAdmissions == limits.evaluations()) {
      failed = true; throw new IOException("GSS evaluation limit");
    }
    ++evaluationAdmissions;
  }

  public DataTransferEncryptorMessageProto readControl() throws IOException {
    requireLive();
    try {
      int length = PrisenaGssWire.length(input, limits.controlBytes());
      reserveControl(length);
      byte[] body = PrisenaGssWire.body(input, length);
      PrisenaGssWire.scan(body, PrisenaGssWire.Schema.CONTROL, limits);
      CodedInputStream coded = CodedInputStream.newInstance(body);
      coded.setSizeLimit(limits.controlBytes());
      coded.setRecursionLimit(limits.depth() - 1);
      DataTransferEncryptorMessageProto proto = DataTransferEncryptorMessageProto.parseFrom(coded);
      if (!coded.isAtEnd() || proto.getStatus().getNumber() != 0) {
        throw new IOException("GSS control status refused");
      }
      return proto;
    } catch (IOException e) {
      failed = true; throw new IOException("GSS control framing refused");
    }
  }

  /** Write SUCCESS with bounded opaque payload; no generated-message copy first. */
  public void writeControl(byte[] payload) throws IOException {
    Objects.requireNonNull(payload, "payload");
    requireLive();
    try {
      if (payload.length > limits.controlBytes()) throw new IOException("GSS control limit");
      int size = 3 + varintSize(payload.length) + payload.length;
      reserveControl(size);
      prefix(size); output.write(8); output.write(0); output.write(18);
      prefix(payload.length); output.write(payload);
    } catch (IOException e) {
      failed = true; throw new IOException("GSS control output refused");
    }
  }

  /** A single fixed failure envelope; never accepts exception/peer diagnostic text. */
  public void writeFailure() throws IOException {
    requireLive();
    try {
      int size = 3 + varintSize(FAILURE.length) + FAILURE.length;
      reserveControl(size);
      prefix(size); output.write(8); output.write(2); output.write(26);
      prefix(FAILURE.length); output.write(FAILURE);
      failed = true;
    } catch (IOException e) {
      failed = true; throw new IOException("GSS failure output refused");
    }
  }

  public byte[] readProtectedRecord() throws IOException {
    requireLive();
    try {
      long length = 0;
      for (int i = 0; i < 4; i++) length = (length << 8) | PrisenaGssWire.required(input);
      if (length == 0 || length > limits.encodedBytes()) throw new IOException("GSS record limit");
      return PrisenaGssWire.body(input, (int)length);
    } catch (IOException e) {
      failed = true; throw new IOException("GSS record input refused");
    }
  }

  /** Input has already been produced by the real provider; this cannot bound it. */
  public void checkDecodedRecord(byte[] decoded) throws IOException {
    Objects.requireNonNull(decoded, "decoded");
    requireLive();
    if (decoded.length > limits.decodedBytes()) {
      failed = true; throw new IOException("GSS decoded record limit");
    }
  }

  /** Emit one already-wrapped record after validating its full output size. */
  public void writeProtectedRecord(byte[] encoded) throws IOException {
    Objects.requireNonNull(encoded, "encoded");
    requireLive();
    try {
      int length = encoded.length;
      if (length == 0 || length > limits.encodedBytes()) throw new IOException("GSS record limit");
      output.write(length >>> 24); output.write(length >>> 16);
      output.write(length >>> 8); output.write(length); output.write(encoded);
    } catch (IOException e) {
      failed = true; throw new IOException("GSS record output refused");
    }
  }

  private void requireLive() throws IOException {
    if (failed) throw new IOException("GSS frame input/output is terminal");
  }

  private void reserveControl(int length) throws IOException {
    if (length > limits.controlBytes() || length > limits.aggregateBytes() - controlBytesReserved) {
      throw new IOException("GSS control budget");
    }
    controlBytesReserved += length;
  }

  private static int varintSize(int value) {
    int count = 1;
    while (value >= 128) { ++count; value >>>= 7; }
    return count;
  }

  private void prefix(int value) throws IOException {
    while (value >= 128) { output.write((value & 127) | 128); value >>>= 7; }
    output.write(value);
  }
}
