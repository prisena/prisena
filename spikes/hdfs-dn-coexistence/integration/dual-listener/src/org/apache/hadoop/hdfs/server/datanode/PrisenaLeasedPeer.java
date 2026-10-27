package org.apache.hadoop.hdfs.server.datanode;

import java.io.FilterInputStream;
import java.io.FilterOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.channels.ReadableByteChannel;
import org.apache.hadoop.hdfs.net.Peer;
import org.apache.hadoop.hdfs.server.datanode.prisena.PrisenaTransferService;
import org.apache.hadoop.net.unix.DomainSocket;

/** Only the admitted lease may close this actual TCP peer or its stream aliases. */
final class PrisenaLeasedPeer implements Peer {
  static final int MAX_GSS_READ_TIMEOUT_MILLIS = 10000;
  private final Peer raw;
  private final PrisenaTransferService.PendingTransfer pending;
  private final boolean gss;
  private InputStream input;
  private OutputStream output;
  private ReadableByteChannel channel;

  PrisenaLeasedPeer(Peer raw, PrisenaTransferService.PendingTransfer pending, boolean gss) {
    this.raw = raw;
    this.pending = pending;
    this.gss = gss;
  }

  @Override public synchronized InputStream getInputStream() throws IOException {
    if (input == null) {
      input = new FilterInputStream(raw.getInputStream()) {
        @Override public void close() throws IOException { PrisenaLeasedPeer.this.close(); }
      };
    }
    return input;
  }

  @Override public synchronized OutputStream getOutputStream() throws IOException {
    if (output == null) {
      output = new FilterOutputStream(raw.getOutputStream()) {
        @Override public void write(byte[] value, int offset, int length) throws IOException {
          out.write(value, offset, length);
        }
        @Override public void close() throws IOException { PrisenaLeasedPeer.this.close(); }
      };
    }
    return output;
  }

  @Override public synchronized ReadableByteChannel getInputStreamChannel() {
    if (channel == null) {
      ReadableByteChannel actual = raw.getInputStreamChannel();
      if (actual == null) return null;
      channel = new ReadableByteChannel() {
        @Override public int read(ByteBuffer target) throws IOException { return actual.read(target); }
        @Override public boolean isOpen() { return actual.isOpen(); }
        @Override public void close() throws IOException { PrisenaLeasedPeer.this.close(); }
      };
    }
    return channel;
  }

  @Override public void close() throws IOException {
    if (pending.requestPeerClose() != PrisenaTransferService.CloseResult.CLOSED) {
      throw new IOException("admitted TCP peer close remains uncertain");
    }
  }
  @Override public void setReadTimeout(int value) throws IOException {
    if (gss && (value < 1 || value > MAX_GSS_READ_TIMEOUT_MILLIS)) {
      throw new IOException("GSS peer read timeout outside frozen finite cohort");
    }
    raw.setReadTimeout(value);
  }
  @Override public void setWriteTimeout(int value) throws IOException { raw.setWriteTimeout(value); }
  @Override public int getReceiveBufferSize() throws IOException { return raw.getReceiveBufferSize(); }
  @Override public boolean getTcpNoDelay() throws IOException { return raw.getTcpNoDelay(); }
  @Override public boolean isClosed() { return raw.isClosed(); }
  @Override public String getRemoteAddressString() { return raw.getRemoteAddressString(); }
  @Override public String getLocalAddressString() { return raw.getLocalAddressString(); }
  @Override public boolean isLocal() { return raw.isLocal(); }
  @Override public boolean hasSecureChannel() { return raw.hasSecureChannel(); }
  @Override public DomainSocket getDomainSocket() { return null; }
}
