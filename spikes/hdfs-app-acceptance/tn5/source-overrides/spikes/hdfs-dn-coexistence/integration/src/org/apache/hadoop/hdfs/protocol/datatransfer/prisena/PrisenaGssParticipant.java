package org.apache.hadoop.hdfs.protocol.datatransfer.prisena;

import com.sun.security.jgss.ExtendedGSSContext;
import com.sun.security.jgss.InquireType;
import java.io.Closeable;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Objects;
import org.ietf.jgss.GSSContext;
import org.ietf.jgss.GSSException;
import org.ietf.jgss.MessageProp;

/** Private context owner for the GSS listener; never creates or acquires credentials. */
final class PrisenaGssParticipant implements Closeable {
  private enum Phase { ESTABLISHING, ESTABLISHED, READY, FAILED, CLOSED }
  private static final String KERBEROS = "1.2.840.113554.1.2.2";
  private static final byte[] KERBEROS_OID = {
      0x2a, (byte) 0x86, 0x48, (byte) 0x86, (byte) 0xf7, 0x12, 0x01, 0x02, 0x02};
  private static final int PRINCIPAL_BYTES = 4096;
  private final Thread owner = Thread.currentThread();
  private final String expectedAcceptor;
  private final PrisenaGssLimits limits;
  private ExtendedGSSContext context;
  private Phase phase = Phase.ESTABLISHING;
  private boolean firstToken = true;
  private boolean disposeAttempted;
  private String authenticatedPrincipal;
  private int[] establishedMetadata;
  private int outboundEncodedLimit;
  private int outboundPlaintextLimit;

  /** Caller retains the context on constructor refusal; success transfers exclusive ownership. */
  PrisenaGssParticipant(GSSContext acceptor, String exactAcceptorPrincipal,
      PrisenaGssLimits limits) throws IOException {
    Objects.requireNonNull(acceptor, "acceptor");
    this.limits = Objects.requireNonNull(limits, "limits");
    requirePrincipal(exactAcceptorPrincipal, true);
    expectedAcceptor = exactAcceptorPrincipal;
    try {
      if (!"true".equals(System.getProperty("javax.security.auth.useSubjectCredsOnly"))) {
        throw new IOException("explicit Subject-only GSS policy required");
      }
      if (!(acceptor instanceof ExtendedGSSContext) || acceptor.isEstablished()
          || acceptor.isProtReady() || acceptor.isInitiator()) {
        throw new IOException("explicit fresh unestablished GSS acceptor required");
      }
    } catch (GSSException | RuntimeException failure) {
      throw new IOException("GSS acceptor state unavailable");
    }
    // Final constructor operation: no later validation/allocation can obscure ownership transfer.
    context = (ExtendedGSSContext) acceptor;
  }

  byte[] accept(byte[] token) throws IOException {
    requirePhase(Phase.ESTABLISHING);
    boolean completed = false;
    try {
      if (token == null || token.length == 0 || token.length > limits.controlBytes()) {
        throw new IOException("GSS initial/continuation token refused");
      }
      if (firstToken) {
        requireKerberosInitialToken(token);
        firstToken = false;
      }
      byte[] output = context.acceptSecContext(token, 0, token.length);
      if (output != null && output.length > limits.controlBytes()) {
        throw new IOException("GSS returned control token limit");
      }
      if (context.isEstablished()) {
        confirmContext();
        phase = Phase.ESTABLISHED;
      }
      completed = true;
      return output;
    } catch (GSSException | RuntimeException failure) {
      throw new IOException("GSS context establishment refused");
    } finally {
      if (!completed) fail();
    }
  }

  /** Non-secret checked identity only; no context, credential or token escapes. */
  String authenticatedPrincipalForAcceptance() throws IOException {
    requirePhase(Phase.READY);
    if (authenticatedPrincipal == null) throw new IOException("GSS checked identity unavailable");
    return authenticatedPrincipal;
  }

  boolean established() throws IOException {
    requireOwner();
    if (phase == Phase.FAILED || phase == Phase.CLOSED) throw new IOException("GSS participant is terminal");
    return phase == Phase.ESTABLISHED || phase == Phase.READY;
  }

  byte[] wrapControl(byte[] plain) throws IOException {
    requirePhase(Phase.ESTABLISHED);
    boolean completed = false;
    try {
      confirmContext();
      if (plain == null || plain.length != 4
          || context.getWrapSizeLimit(0, false, limits.controlBytes()) < plain.length) {
        throw new IOException("GSS layer control limit");
      }
      MessageProp properties = new MessageProp(0, false);
      byte[] encoded = context.wrap(plain, 0, plain.length, properties);
      requireProperties(properties, false);
      if (encoded == null || encoded.length == 0 || encoded.length > limits.controlBytes()) {
        throw new IOException("GSS layer control output limit");
      }
      completed = true;
      return encoded;
    } catch (GSSException | RuntimeException failure) {
      throw new IOException("GSS layer control wrap refused");
    } finally {
      if (!completed) fail();
    }
  }

  byte[] unwrapControl(byte[] encoded) throws IOException {
    requirePhase(Phase.ESTABLISHED);
    boolean completed = false;
    try {
      confirmContext();
      if (encoded == null || encoded.length == 0 || encoded.length > limits.controlBytes()) {
        throw new IOException("GSS layer control input limit");
      }
      MessageProp properties = new MessageProp(0, false);
      byte[] plain = context.unwrap(encoded, 0, encoded.length, properties);
      requireProperties(properties, false);
      // This route selects absent authzid/default self-authorization only.
      if (plain == null || plain.length != 4) throw new IOException("GSS layer selection refused");
      completed = true;
      return plain;
    } catch (GSSException | RuntimeException failure) {
      throw new IOException("GSS layer selection unwrap refused");
    } finally {
      if (!completed) fail();
    }
  }

  void finishNegotiation(int peerReceiveMax) throws IOException {
    requirePhase(Phase.ESTABLISHED);
    boolean completed = false;
    try {
      confirmContext();
      if (peerReceiveMax <= 0 || peerReceiveMax > 0x00ffffff || authenticatedPrincipal == null) {
        throw new IOException("GSS layer receive maximum refused");
      }
      outboundEncodedLimit = Math.min(peerReceiveMax, limits.encodedBytes());
      int actualLimit = context.getWrapSizeLimit(0, true, outboundEncodedLimit);
      if (actualLimit <= 0) throw new IOException("GSS confidential plaintext limit unavailable");
      outboundPlaintextLimit = Math.min(actualLimit, limits.decodedBytes());
      // Absent authzid authorizes the checked actual source principal as itself.
      phase = Phase.READY;
      completed = true;
    } catch (GSSException | RuntimeException failure) {
      throw new IOException("GSS confidential layer refused");
    } finally {
      if (!completed) fail();
    }
  }

  int plaintextLimit() throws IOException {
    requirePhase(Phase.READY);
    return outboundPlaintextLimit;
  }

  byte[] wrapRecord(byte[] plain, int offset, int length) throws IOException {
    requirePhase(Phase.READY);
    boolean completed = false;
    try {
      Objects.checkFromIndexSize(offset, length, plain.length);
      if (length <= 0 || length > outboundPlaintextLimit) throw new IOException("GSS plaintext record limit");
      confirmContext();
      MessageProp properties = new MessageProp(0, true);
      byte[] encoded = context.wrap(plain, offset, length, properties);
      requireProperties(properties, true);
      if (encoded == null || encoded.length == 0 || encoded.length > outboundEncodedLimit) {
        throw new IOException("GSS protected peer record limit");
      }
      completed = true;
      return encoded;
    } catch (GSSException | RuntimeException failure) {
      throw new IOException("GSS confidential record wrap refused");
    } finally {
      if (!completed) fail();
    }
  }

  byte[] unwrapRecord(byte[] encoded) throws IOException {
    requirePhase(Phase.READY);
    boolean completed = false;
    try {
      if (encoded == null || encoded.length == 0 || encoded.length > limits.encodedBytes()) {
        throw new IOException("GSS protected input record limit");
      }
      confirmContext();
      MessageProp properties = new MessageProp(0, false);
      byte[] plain = context.unwrap(encoded, 0, encoded.length, properties);
      requireProperties(properties, true);
      if (plain == null || plain.length > limits.decodedBytes()) throw new IOException("GSS decoded record limit");
      completed = true;
      return plain;
    } catch (GSSException | RuntimeException failure) {
      throw new IOException("GSS confidential record unwrap refused");
    } finally {
      if (!completed) fail();
    }
  }

  private void confirmContext() throws GSSException, IOException {
    if (!context.isEstablished() || context.isInitiator()
        || !KERBEROS.equals(context.getMech().toString())) throw new IOException("GSS established context refused");
    String source = context.getSrcName().toString();
    String target = context.getTargName().toString();
    requirePrincipal(source, false);
    if (!expectedAcceptor.equals(target)
        || (authenticatedPrincipal != null && !authenticatedPrincipal.equals(source))) {
      throw new IOException("GSS established identity refused");
    }
    Object value = context.inquireSecContext(InquireType.PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1);
    if (!(value instanceof int[])) throw new IOException("GSS metadata type refused");
    int[] metadata = (int[]) value;
    if (metadata.length != 9 || metadata[0] != 1 || metadata[1] != 1 || metadata[2] != 1
        || metadata[3] != 20 || metadata[4] != 32 || metadata[5] < 0 || metadata[5] > 2
        || (metadata[6] & ~0x3f) != 0 || (metadata[7] & ~0x3f) != 0 || metadata[8] != 0) {
      throw new IOException("GSS metadata contract refused");
    }
    int effective = (metadata[6] & 0x33) | ((metadata[6] & 0x0c) != 0 ? 0x0c : 0)
        | (metadata[8] == 1 ? 0x01 : 0);
    if (metadata[7] != effective || (effective & 0x3e) != 0x3e || (effective & 0x41) != 0
        || context.getMutualAuthState() != ((effective & 0x02) != 0)
        || context.getReplayDetState() != ((effective & 0x04) != 0)
        || context.getSequenceDetState() != ((effective & 0x08) != 0)
        || context.getConfState() != ((effective & 0x10) != 0)
        || context.getIntegState() != ((effective & 0x20) != 0)
        || context.getAnonymityState() != ((effective & 0x40) != 0)
        || (establishedMetadata != null && !Arrays.equals(establishedMetadata, metadata))) {
      throw new IOException("GSS effective metadata refused");
    }
    if (establishedMetadata == null) establishedMetadata = Arrays.copyOf(metadata, metadata.length);
    authenticatedPrincipal = source;
  }

  private static void requireProperties(MessageProp properties, boolean privacy) throws IOException {
    if (properties.getPrivacy() != privacy || properties.getQOP() != 0
        || properties.isDuplicateToken() || properties.isOldToken()
        || properties.isUnseqToken() || properties.isGapToken()) throw new IOException("GSS message protection refused");
  }

  private static void requirePrincipal(String value, boolean service) throws IOException {
    if (value == null || value.isEmpty() || value.length() > PRINCIPAL_BYTES
        || value.getBytes(StandardCharsets.UTF_8).length > PRINCIPAL_BYTES
        || value.contains("_HOST")) throw new IOException("explicit complete GSS principal required");
    int realm = value.lastIndexOf('@');
    int slash = value.indexOf('/');
    if (realm <= 0 || realm == value.length() - 1
        || (service && (slash <= 0 || slash >= realm - 1))) throw new IOException("explicit complete GSS principal required");
    for (int index = 0; index < value.length(); index++) {
      char character = value.charAt(index);
      if (character < 32 || character == 127) throw new IOException("GSS principal character refused");
    }
  }

  /** Reads only the finite outer InitialContextToken/OID, never AP-REQ fields. */
  private static void requireKerberosInitialToken(byte[] token) throws IOException {
    if (token.length < 2 || (token[0] & 0xff) != 0x60) throw new IOException("standard Kerberos initial token required");
    int first = token[1] & 0xff;
    int offset = 2;
    int length = first;
    if (first >= 128) {
      int count = first & 0x7f;
      if (count == 0 || count > 3 || token.length < 2 + count || token[2] == 0) {
        throw new IOException("GSS initial token length refused");
      }
      length = 0;
      for (int index = 0; index < count; index++) length = (length << 8) | (token[offset++] & 0xff);
      if (length < 128 || (count > 1 && length < (1 << (8 * (count - 1))))) {
        throw new IOException("GSS initial token length refused");
      }
    }
    if (length != token.length - offset || length <= KERBEROS_OID.length + 2
        || (token[offset++] & 0xff) != 0x06 || (token[offset++] & 0xff) != KERBEROS_OID.length) {
      throw new IOException("standard Kerberos initial token required");
    }
    for (byte expected : KERBEROS_OID) {
      if (token[offset++] != expected) throw new IOException("alternate GSS mechanism refused");
    }
  }

  void requireReady() throws IOException { requirePhase(Phase.READY); }
  void fail() { if (phase != Phase.CLOSED) phase = Phase.FAILED; }

  private void requirePhase(Phase required) throws IOException {
    requireOwner();
    if (phase != required) throw new IOException("GSS participant state refused");
  }

  private void requireOwner() throws IOException {
    if (Thread.currentThread() != owner) throw new IOException("GSS owner thread required");
  }

  @Override public void close() throws IOException {
    requireOwner();
    if (phase == Phase.CLOSED) return;
    if (disposeAttempted) throw new IOException("GSS context disposal remains uncertain");
    disposeAttempted = true;
    phase = Phase.FAILED;
    try {
      context.dispose();
      context = null;
      establishedMetadata = null;
      authenticatedPrincipal = null;
      phase = Phase.CLOSED;
    } catch (GSSException | RuntimeException failure) {
      throw new IOException("GSS context disposal remains uncertain");
    }
  }
}
