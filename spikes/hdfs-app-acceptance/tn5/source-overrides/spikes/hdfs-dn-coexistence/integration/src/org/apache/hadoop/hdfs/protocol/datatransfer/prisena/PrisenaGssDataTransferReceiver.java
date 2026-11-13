package org.apache.hadoop.hdfs.protocol.datatransfer.prisena;

import java.io.Closeable;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.PushbackInputStream;
import java.util.Objects;
import java.util.Optional;
import org.apache.hadoop.hdfs.protocol.datatransfer.IOStreamPair;
import org.apache.hadoop.hdfs.protocol.datatransfer.sasl.DataTransferSaslUtil;
import org.ietf.jgss.GSSContext;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.OpReadBlockProto;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.ClientReadStatusProto;

/** Caller-confined GSS-only Hadoop receiver; its external peer owner owns raw streams. */
public final class PrisenaGssDataTransferReceiver implements Closeable {
  private static final byte[] EMPTY = new byte[0];
  private final Thread owner = Thread.currentThread();
  private final PushbackInputStream input;
  private final OutputStream output;
  private final PrisenaGssFrames frames;
  private final PrisenaGssParticipant participant;
  private final PrisenaGssProtectedInput protectedInput;
  private final IOStreamPair streamPair;
  private final PrisenaGssReadInput readInput;
  private final PrisenaGssLimits limits;
  private boolean negotiationStarted;
  private boolean ready;
  private boolean failed;
  private boolean closed;
  private boolean inputEnded;

  /**
   * Success takes exclusive context ownership. On constructor refusal the caller still owns it.
   * The trusted caller creates this fresh acceptor using explicit ACCEPT_ONLY credentials under
   * the captured DataNode UGI, then constructs/runs/closes this owner on that same worker thread.
   * Input/output remain borrowed: close/wakeup and actual worker join belong to the peer owner.
   */
  public PrisenaGssDataTransferReceiver(GSSContext acceptor, String exactAcceptorPrincipal,
      PrisenaGssLimits limits, InputStream input, OutputStream output) throws IOException {
    this.limits = Objects.requireNonNull(limits, "limits");
    this.input = new PushbackInputStream(Objects.requireNonNull(input, "input"), 1);
    this.output = Objects.requireNonNull(output, "output");
    frames = new PrisenaGssFrames(this.input, this.output, limits);
    protectedInput = new PrisenaGssProtectedInput(this);
    PrisenaGssProtectedOutput protectedOutput = new PrisenaGssProtectedOutput(this);
    streamPair = new IOStreamPair(protectedInput, protectedOutput);
    readInput = new PrisenaGssReadInput(protectedInput, limits);
    // All receiver construction precedes the final context ownership transfer.
    participant = new PrisenaGssParticipant(acceptor, exactAcceptorPrincipal, limits);
  }

  /** Actual bounded Hadoop/GSS/RFC4752 negotiation; failure retains this closeable owner. */
  /** Acceptance-only text observation, available only after actual privacy negotiation. */
  public String authenticatedPrincipalForAcceptance() throws IOException {
    requireOwner();
    if (closed || failed || !negotiationStarted) throw new IOException("GSS identity unavailable");
    return participant.authenticatedPrincipalForAcceptance();
  }

  public void negotiate() throws IOException {
    requireOwner();
    if (negotiationStarted || closed || failed) throw new IOException("GSS receiver negotiation state refused");
    negotiationStarted = true;
    boolean completed = false;
    try {
      checkDeadline();
      int magic = 0;
      for (int index = 0; index < 4; index++) {
        int next = input.read();
        if (next < 0) throw new IOException("GSS transfer magic unavailable");
        magic = (magic << 8) | next;
      }
      if (magic != DataTransferSaslUtil.SASL_TRANSFER_MAGIC_NUMBER) throw new IOException("GSS transfer magic refused");
      checkDeadline();
      while (true) {
        byte[] token = readControl();
        evaluate();
        byte[] returned = participant.accept(token);
        checkDeadline();
        if (participant.established()) {
          // This finite mutual-Kerberos route sends the actual final server token first.
          if (returned == null || returned.length == 0) throw new IOException("GSS mutual completion token unavailable");
          writeControl(returned);
          if (readControl().length != 0) throw new IOException("GSS final empty SASL response required");
          break;
        }
        writeControl(returned == null ? EMPTY : returned);
      }
      int receiveMax = limits.encodedBytes();
      byte[] offer = {4, (byte) (receiveMax >>> 16), (byte) (receiveMax >>> 8), (byte) receiveMax};
      evaluate();
      byte[] protectedOffer = participant.wrapControl(offer);
      checkDeadline();
      writeControl(protectedOffer);
      byte[] protectedSelection = readControl();
      evaluate();
      byte[] selection = participant.unwrapControl(protectedSelection);
      checkDeadline();
      if (selection[0] != 4) throw new IOException("GSS auth-conf-only selection required");
      int peerReceiveMax = ((selection[1] & 0xff) << 16) | ((selection[2] & 0xff) << 8) | (selection[3] & 0xff);
      participant.finishNegotiation(peerReceiveMax);
      checkDeadline();
      // Hadoop's outer exchange requires a final SUCCESS reply even with no GSS token.
      // This is not another GSS accept/evaluation or an RFC4752 mechanism token.
      writeControl(EMPTY);
      // Actual selection, self-authorization, metadata and flushed outer SUCCESS precede access.
      ready = true;
      completed = true;
    } catch (IOException | RuntimeException failure) {
      throw new IOException("GSS DataTransfer negotiation refused");
    } finally {
      if (!completed) terminal();
    }
  }

  /** Same protected stream adapters for the actual DataXceiver/BlockSender path. */
  public IOStreamPair streams() throws IOException {
    requireReady();
    return streamPair;
  }

  /** Admit one logical READ_BLOCK; parser refusal makes every stream terminal. */
  public Optional<OpReadBlockProto> readReadBlock() throws IOException {
    requireReady();
    try {
      return readInput.readReadBlock();
    } catch (IOException | RuntimeException failure) {
      terminal();
      throw new IOException("GSS logical read refused");
    }
  }

  /** Admit the trailing ack under the same terminal owner; no parser handle escapes. */
  public ClientReadStatusProto readClientReadStatus() throws IOException {
    requireReady();
    try {
      return readInput.readClientReadStatus();
    } catch (IOException | RuntimeException failure) {
      terminal();
      throw new IOException("GSS logical ack refused");
    }
  }

  private byte[] readControl() throws IOException {
    checkDeadline();
    byte[] payload = frames.readControl().getPayload().toByteArray();
    checkDeadline();
    return payload;
  }

  private void writeControl(byte[] payload) throws IOException {
    checkDeadline();
    frames.writeControl(payload);
    output.flush();
    checkDeadline();
  }

  private void evaluate() throws IOException {
    checkDeadline();
    frames.beginEvaluation();
  }

  private void checkDeadline() throws IOException {
    if (System.nanoTime() - frames.handshakeDeadlineNanos() >= 0) throw new IOException("GSS handshake deadline exceeded");
  }

  byte[] readRecord() throws IOException {
    requireReady();
    if (inputEnded) return null;
    boolean completed = false;
    try {
      // Only EOF before the first prefix byte is clean. Framing owns every remaining byte.
      int first = input.read();
      if (first < 0) {
        inputEnded = true;
        completed = true;
        return null;
      }
      input.unread(first);
      byte[] plain = participant.unwrapRecord(frames.readProtectedRecord());
      frames.checkDecodedRecord(plain);
      completed = true;
      return plain;
    } catch (IOException | RuntimeException failure) {
      throw new IOException("GSS protected input refused");
    } finally {
      if (!completed) terminal();
    }
  }

  int plaintextLimit() throws IOException {
    requireReady();
    return participant.plaintextLimit();
  }

  void writeRecord(byte[] plain, int offset, int length) throws IOException {
    requireReady();
    boolean completed = false;
    try {
      frames.writeProtectedRecord(participant.wrapRecord(plain, offset, length));
      completed = true;
    } catch (IOException | RuntimeException failure) {
      throw new IOException("GSS protected output refused");
    } finally {
      if (!completed) terminal();
    }
  }

  void flushProtected() throws IOException {
    requireReady();
    boolean completed = false;
    try {
      output.flush();
      completed = true;
    } catch (IOException | RuntimeException failure) {
      throw new IOException("GSS protected flush refused");
    } finally {
      if (!completed) terminal();
    }
  }

  void requireReady() throws IOException {
    requireOwner();
    if (!ready || failed || closed) throw new IOException("GSS protected streams unavailable");
    participant.requireReady();
  }

  IOException refuseEmptyRecords() {
    terminal();
    return new IOException("GSS consecutive empty record limit");
  }

  private void terminal() {
    failed = true;
    ready = false;
    participant.fail();
  }

  private void requireOwner() throws IOException {
    if (Thread.currentThread() != owner) throw new IOException("GSS receiver owner thread required");
  }

  /** Observes context.dispose return only; never closes the external peer or claims native erasure. */
  @Override public void close() throws IOException {
    requireOwner();
    if (closed) return;
    ready = false;
    failed = true;
    try {
      participant.close();
      closed = true;
    } finally {
      protectedInput.discardDecoded();
    }
  }
}
