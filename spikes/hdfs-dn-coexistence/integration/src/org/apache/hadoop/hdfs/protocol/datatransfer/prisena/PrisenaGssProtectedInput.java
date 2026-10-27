package org.apache.hadoop.hdfs.protocol.datatransfer.prisena;

import java.io.IOException;
import java.io.InputStream;
import java.util.Objects;

/** Retains at most one checked provider plaintext record; no raw-stream access escapes. */
final class PrisenaGssProtectedInput extends InputStream {
  private static final int MAX_CONSECUTIVE_EMPTY_RECORDS = 8;
  private final PrisenaGssDataTransferReceiver receiver;
  private byte[] decoded;
  private int position;
  private boolean ended;

  PrisenaGssProtectedInput(PrisenaGssDataTransferReceiver receiver) { this.receiver = receiver; }

  @Override public int read() throws IOException {
    receiver.requireReady();
    if (!ensureRecord()) return -1;
    int value = decoded[position++] & 0xff;
    releaseConsumed();
    return value;
  }

  @Override public int read(byte[] target, int offset, int length) throws IOException {
    Objects.checkFromIndexSize(offset, length, Objects.requireNonNull(target, "target").length);
    receiver.requireReady();
    if (length == 0) return 0;
    if (!ensureRecord()) return -1;
    int count = Math.min(length, decoded.length - position);
    System.arraycopy(decoded, position, target, offset, count);
    position += count;
    releaseConsumed();
    return count;
  }

  private boolean ensureRecord() throws IOException {
    if (decoded != null) return true;
    if (ended) return false;
    int empty = 0;
    while (true) {
      byte[] next = receiver.readRecord();
      if (next == null) { ended = true; return false; }
      if (next.length == 0) {
        if (++empty > MAX_CONSECUTIVE_EMPTY_RECORDS) throw receiver.refuseEmptyRecords();
      } else {
        decoded = next;
        position = 0;
        return true;
      }
    }
  }

  private void releaseConsumed() {
    if (position == decoded.length) { decoded = null; position = 0; }
  }

  @Override public int available() throws IOException {
    receiver.requireReady();
    return decoded == null ? 0 : decoded.length - position;
  }

  @Override public void close() throws IOException {
    receiver.close();
  }

  void discardDecoded() {
    decoded = null;
    position = 0;
    ended = true;
  }
}
