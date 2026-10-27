package org.apache.hadoop.hdfs.protocol.datatransfer.prisena;

import java.io.IOException;
import java.io.OutputStream;
import java.util.Objects;

/** Splits writes at the same context's actual confidential plaintext/peer-token limit. */
final class PrisenaGssProtectedOutput extends OutputStream {
  private final PrisenaGssDataTransferReceiver receiver;
  private final byte[] single = new byte[1];

  PrisenaGssProtectedOutput(PrisenaGssDataTransferReceiver receiver) { this.receiver = receiver; }

  @Override public void write(int value) throws IOException {
    receiver.requireReady();
    single[0] = (byte) value;
    receiver.writeRecord(single, 0, 1);
  }

  @Override public void write(byte[] plain, int offset, int length) throws IOException {
    Objects.checkFromIndexSize(offset, length, Objects.requireNonNull(plain, "plain").length);
    receiver.requireReady();
    int limit = receiver.plaintextLimit();
    int position = offset;
    int remaining = length;
    while (remaining > 0) {
      int count = Math.min(limit, remaining);
      receiver.writeRecord(plain, position, count);
      position += count;
      remaining -= count;
    }
  }

  @Override public void flush() throws IOException { receiver.flushProtected(); }
  @Override public void close() throws IOException { receiver.close(); }
}
