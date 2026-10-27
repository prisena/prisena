/**
 * Licensed to the Apache Software Foundation (ASF) under one
 * or more contributor license agreements.  See the NOTICE file
 * distributed with this work for additional information
 * regarding copyright ownership.  The ASF licenses this file
 * to you under the Apache License, Version 2.0 (the
 * "License"); you may not use this file except in compliance
 * with the License.  You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package org.apache.hadoop.hdfs.protocol.datatransfer.sasl;

import static org.apache.hadoop.fs.CommonConfigurationKeysPublic.HADOOP_SECURITY_SASL_CUSTOMIZEDCALLBACKHANDLER_CLASS_KEY;
import static org.apache.hadoop.hdfs.client.HdfsClientConfigKeys.DFS_DATA_TRANSFER_PROTECTION_KEY;
import static org.apache.hadoop.hdfs.client.HdfsClientConfigKeys.DFS_ENCRYPT_DATA_TRANSFER_CIPHER_SUITES_KEY;
import static org.apache.hadoop.hdfs.protocol.datatransfer.sasl.DataTransferSaslUtil.*;

import org.apache.hadoop.classification.VisibleForTesting;
import java.io.ByteArrayInputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.io.InterruptedIOException;
import java.lang.reflect.Field;
import java.security.MessageDigest;
import java.security.PrivilegedExceptionAction;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.TimeUnit;
import javax.crypto.spec.SecretKeySpec;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.DataTransferEncryptorMessageProto;
import org.apache.hadoop.thirdparty.protobuf.ByteString;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

import javax.security.auth.callback.Callback;
import javax.security.auth.callback.CallbackHandler;
import javax.security.auth.callback.NameCallback;
import javax.security.auth.callback.PasswordCallback;
import javax.security.auth.callback.UnsupportedCallbackException;
import javax.security.sasl.AuthorizeCallback;
import javax.security.sasl.RealmCallback;
import javax.security.sasl.Sasl;
import javax.security.sasl.SaslException;

import org.apache.commons.codec.binary.Base64;
import org.apache.hadoop.classification.InterfaceAudience;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.crypto.CipherOption;
import org.apache.hadoop.hdfs.net.Peer;
import org.apache.hadoop.hdfs.protocol.DatanodeID;
import org.apache.hadoop.hdfs.protocol.datatransfer.IOStreamPair;
import org.apache.hadoop.hdfs.protocol.datatransfer.InvalidEncryptionKeyException;
import org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos.DataTransferEncryptorMessageProto.DataTransferEncryptorStatus;
import org.apache.hadoop.hdfs.security.token.block.BlockPoolTokenSecretManager;
import org.apache.hadoop.hdfs.security.token.block.BlockTokenIdentifier;
import org.apache.hadoop.hdfs.security.token.block.InvalidBlockTokenException;
import org.apache.hadoop.hdfs.server.datanode.DNConf;
import org.apache.hadoop.security.CustomizedCallbackHandler;
import org.apache.hadoop.security.SaslPropertiesResolver;
import org.apache.hadoop.security.SecurityUtil;
import org.apache.hadoop.security.UserGroupInformation;
import org.apache.hadoop.security.token.SecretManager;
import org.apache.hadoop.util.Lists;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;


/**
 * Negotiates SASL for DataTransferProtocol on behalf of a server.  There are
 * two possible supported variants of SASL negotiation: either a general-purpose
 * negotiation supporting any quality of protection, or a specialized
 * negotiation that enforces privacy as the quality of protection using a
 * cryptographically strong encryption key.
 *
 * This class is used in the DataNode for handling inbound connections.
 */
@InterfaceAudience.Private
public class SaslDataTransferServer {

  private static final Logger LOG = LoggerFactory.getLogger(
    SaslDataTransferServer.class);

  private final BlockPoolTokenSecretManager blockPoolTokenSecretManager;
  private final DNConf dnConf;

  // Store the most recent successfully negotiated QOP,
  // for testing purpose only
  private String negotiatedQOP;

  // Disposable proof limits, not production admission policy.
  private static final int PROOF_MAX_ROUNDS = 8;
  private static final int PROOF_MAX_FRAME = 64 * 1024;
  private static final int PROOF_MAX_BYTES = 256 * 1024;
  private static final long PROOF_TIMEOUT_MILLIS = 10_000L;
  private final String proofPrincipal;
  private final String proofProtocol;
  private final String proofServerName;
  private final Set<String> proofAllowedClients;


  /**
   * Creates a new SaslDataTransferServer.
   *
   * @param dnConf configuration of DataNode
   * @param blockPoolTokenSecretManager used for checking block access tokens
   *   and encryption keys
   */
  public SaslDataTransferServer(DNConf dnConf,
      BlockPoolTokenSecretManager blockPoolTokenSecretManager) {
    this.blockPoolTokenSecretManager = blockPoolTokenSecretManager;
    this.dnConf = dnConf;
    Configuration conf = dnConf.getConf();
    if (!conf.getBoolean("prisena.proof.dn.gss.enabled", false)
        || !conf.getBoolean("dfs.block.access.token.enable", false)) {
      throw new IllegalStateException("controlled GSS proof and block tokens required");
    }
    proofPrincipal = conf.getTrimmed("prisena.proof.dn.gss.acceptor.principal", "");
    String[] parts = proofPrincipal.split("[/@]", -1);
    if (proofPrincipal.length() > 256
        || proofPrincipal.chars().anyMatch(Character::isISOControl) || parts.length != 3
        || parts[0].isEmpty() || parts[1].isEmpty() || parts[2].isEmpty()) {
      throw new IllegalStateException("explicit three-part GSS acceptor required");
    }
    proofProtocol = parts[0];
    proofServerName = parts[1];
    proofAllowedClients = new HashSet<>();
    String[] clients = conf.getTrimmedStrings("prisena.proof.dn.gss.allowed.clients");
    if (clients.length == 0 || clients.length > 4) {
      throw new IllegalStateException("one to four explicit proof clients required");
    }
    for (String client : clients) {
      if (client.isEmpty() || client.length() > 256
          || client.chars().anyMatch(Character::isISOControl)) {
        throw new IllegalStateException("bounded explicit proof client required");
      }
      proofAllowedClients.add(client);
    }
    try {
      if (!proofPrincipal.equals(UserGroupInformation.getLoginUser().getUserName())) {
        throw new IOException("GSS acceptor differs from actual DataNode login");
      }
      proofTokenMacMetadata();
      LOG.info("PRISENA_GSS_PROOF_V1 class={} origin={} sha256={} acceptor={} protocol={} server={}",
          getClass().getName(), proofOrigin(getClass()), proofClassSha(getClass()),
          proofPrincipal, proofProtocol, proofServerName);
      LOG.info("PRISENA_GSS_PROOF_V1 class={} origin={} sha256={}",
          SaslParticipant.class.getName(), proofOrigin(SaslParticipant.class),
          proofClassSha(SaslParticipant.class));
    } catch (Exception error) {
      throw new IllegalStateException("controlled GSS proof startup refused", error);
    }
  }

  /**
   * Receives SASL negotiation from a peer on behalf of a server.
   *
   * @param peer connection peer
   * @param underlyingOut connection output stream
   * @param underlyingIn connection input stream
   * @param xferPort data transfer port of DataNode accepting connection
   * @param datanodeId ID of DataNode accepting connection
   * @return new pair of streams, wrapped after SASL negotiation
   * @throws IOException for any error
   */
  public IOStreamPair receive(Peer peer, OutputStream underlyingOut,
      InputStream underlyingIn, int xferPort, DatanodeID datanodeId)
      throws IOException {
    if (!UserGroupInformation.isSecurityEnabled()
        || dnConf.getEncryptDataTransfer()
        || SecurityUtil.isPrivilegedPort(xferPort)
        || peer.hasSecureChannel()
        || dnConf.getTrustedChannelResolver().isTrusted(getPeerAddress(peer))
        || dnConf.getSaslPropsResolver() == null
        || !dnConf.getConf().getTrimmed(
            DFS_ENCRYPT_DATA_TRANSFER_CIPHER_SUITES_KEY, "").isEmpty()) {
      throw new IOException("controlled GSS proof refuses protection bypass or raw cipher");
    }
    return getSaslStreams(peer, underlyingOut, underlyingIn);
  }

  /**
   * Receives SASL negotiation for specialized encrypted handshake.
   *
   * @param peer connection peer
   * @param underlyingOut connection output stream
   * @param underlyingIn connection input stream
   * @return new pair of streams, wrapped after SASL negotiation
   * @throws IOException for any error
   */
  private IOStreamPair getEncryptedStreams(Peer peer,
      OutputStream underlyingOut, InputStream underlyingIn) throws IOException {
    if (peer.hasSecureChannel() ||
        dnConf.getTrustedChannelResolver().isTrusted(getPeerAddress(peer))) {
      return new IOStreamPair(underlyingIn, underlyingOut);
    }

    Map<String, String> saslProps = createSaslPropertiesForEncryption(
      dnConf.getEncryptionAlgorithm());

    if (LOG.isDebugEnabled()) {
      LOG.debug("Server using encryption algorithm " +
        dnConf.getEncryptionAlgorithm());
    }

    final CallbackHandler callbackHandler = new SaslServerCallbackHandler(dnConf.getConf(),
      new PasswordFunction() {
        @Override
        public char[] apply(String userName) throws IOException {
          return encryptionKeyToPassword(getEncryptionKeyFromUserName(userName));
        }
      });
    return doSaslHandshake(peer, underlyingOut, underlyingIn, saslProps,
        callbackHandler);
  }

  /**
   * The SASL handshake for encrypted vs. general-purpose uses different logic
   * for determining the password.  This interface is used to parameterize that
   * logic.  It's similar to a Guava Function, but we need to let it throw
   * exceptions.
   */
  interface PasswordFunction {

    /**
     * Returns the SASL password for the given user name.
     *
     * @param userName SASL user name
     * @return SASL password
     * @throws IOException for any error
     */
    char[] apply(String userName) throws IOException;
  }

  /**
   * Sets user name and password when asked by the server-side SASL object.
   */
  static final class SaslServerCallbackHandler
      implements CallbackHandler {
    private final PasswordFunction passwordFunction;
    private final CustomizedCallbackHandler customizedCallbackHandler;

    /**
     * Creates a new SaslServerCallbackHandler.
     *
     * @param passwordFunction for determing the user's password
     */
    SaslServerCallbackHandler(Configuration conf, PasswordFunction passwordFunction) {
      this.passwordFunction = passwordFunction;
      this.customizedCallbackHandler = CustomizedCallbackHandler.get(
          HADOOP_SECURITY_SASL_CUSTOMIZEDCALLBACKHANDLER_CLASS_KEY, conf);
    }

    @Override
    public void handle(Callback[] callbacks) throws IOException,
        UnsupportedCallbackException {
      NameCallback nc = null;
      PasswordCallback pc = null;
      AuthorizeCallback ac = null;
      List<Callback> unknownCallbacks = null;
      for (Callback callback : callbacks) {
        if (callback instanceof AuthorizeCallback) {
          ac = (AuthorizeCallback) callback;
        } else if (callback instanceof PasswordCallback) {
          pc = (PasswordCallback) callback;
        } else if (callback instanceof NameCallback) {
          nc = (NameCallback) callback;
        } else if (callback instanceof RealmCallback) {
          continue; // realm is ignored
        } else {
          if (unknownCallbacks == null) {
            unknownCallbacks = new ArrayList<>();
          }
          unknownCallbacks.add(callback);
        }
      }

      if (pc != null) {
        pc.setPassword(passwordFunction.apply(nc.getDefaultName()));
      }

      if (ac != null) {
        ac.setAuthorized(true);
        ac.setAuthorizedID(ac.getAuthorizationID());
      }

      if (unknownCallbacks != null) {
        final String name = nc != null ? nc.getDefaultName() : null;
        final char[] password = name != null ? passwordFunction.apply(name) : null;
        customizedCallbackHandler.handleCallbacks(unknownCallbacks, name, password);
      }
    }
  }

  /**
   * Given a secret manager and a username encoded for the encrypted handshake,
   * determine the encryption key.
   * 
   * @param userName containing the keyId, blockPoolId, and nonce.
   * @return secret encryption key.
   * @throws IOException
   */
  private byte[] getEncryptionKeyFromUserName(String userName)
      throws IOException {
    String[] nameComponents = userName.split(NAME_DELIMITER);
    if (nameComponents.length != 3) {
      throw new IOException("Provided name '" + userName + "' has " +
          nameComponents.length + " components instead of the expected 3.");
    }
    int keyId = Integer.parseInt(nameComponents[0]);
    String blockPoolId = nameComponents[1];
    byte[] nonce = Base64.decodeBase64(nameComponents[2]);
    return blockPoolTokenSecretManager.retrieveDataEncryptionKey(keyId,
        blockPoolId, nonce);
  }

  /**
   * Receives SASL negotiation for general-purpose handshake.
   *
   * @param peer connection peer
   * @param underlyingOut connection output stream
   * @param underlyingIn connection input stream
   * @return new pair of streams, wrapped after SASL negotiation
   * @throws IOException for any error
   */
  private IOStreamPair getSaslStreams(Peer peer, OutputStream underlyingOut,
      InputStream underlyingIn) throws IOException {
    if (peer.hasSecureChannel() ||
        dnConf.getTrustedChannelResolver().isTrusted(getPeerAddress(peer))) {
      return new IOStreamPair(underlyingIn, underlyingOut);
    }

    SaslPropertiesResolver saslPropsResolver = dnConf.getSaslPropsResolver();
    Map<String, String> saslProps = saslPropsResolver.getServerProperties(
      getPeerAddress(peer));

    final CallbackHandler callbackHandler = new SaslServerCallbackHandler(dnConf.getConf(),
      new PasswordFunction() {
        @Override
        public char[] apply(String userName) throws IOException {
          return buildServerPassword(userName);
        }
    });
    return doSaslHandshake(peer, underlyingOut, underlyingIn, saslProps,
        callbackHandler);
  }

  /**
   * Calculates the expected correct password on the server side for the
   * general-purpose handshake.  The password consists of the block access
   * token's password (known to the DataNode via its secret manager).  This
   * expects that the client has supplied a user name consisting of its
   * serialized block access token identifier.
   *
   * @param userName SASL user name containing serialized block access token
   *   identifier
   * @return expected correct SASL password
   * @throws IOException for any error
   */    
  private char[] buildServerPassword(String userName) throws IOException {
    BlockTokenIdentifier identifier = deserializeIdentifier(userName);
    byte[] tokenPassword = blockPoolTokenSecretManager.retrievePassword(
      identifier);
    return (new String(Base64.encodeBase64(tokenPassword, false),
      StandardCharsets.UTF_8)).toCharArray();
  }

  /**
   * Deserializes a base64-encoded binary representation of a block access
   * token.
   *
   * @param str String to deserialize
   * @return BlockTokenIdentifier deserialized from str
   * @throws IOException if there is any I/O error
   */
  private BlockTokenIdentifier deserializeIdentifier(String str)
      throws IOException {
    BlockTokenIdentifier identifier = new BlockTokenIdentifier();
    identifier.readFields(new DataInputStream(new ByteArrayInputStream(
      Base64.decodeBase64(str))));
    return identifier;
  }

  @VisibleForTesting
  public String getNegotiatedQOP() {
    return negotiatedQOP;
  }

  /**
   * This method actually executes the server-side SASL handshake.
   *
   * @param peer connection peer
   * @param underlyingOut connection output stream
   * @param underlyingIn connection input stream
   * @param saslProps properties of SASL negotiation
   * @param callbackHandler for responding to SASL callbacks
   * @return new pair of streams, wrapped after SASL negotiation
   * @throws IOException for any error
   */
  private IOStreamPair doSaslHandshake(Peer peer, OutputStream underlyingOut,
      InputStream underlyingIn, Map<String, String> saslProps,
      CallbackHandler callbackHandler) throws IOException {
    if (!"auth-conf".equals(saslProps.get(Sasl.QOP))) {
      throw new IOException("controlled GSS proof requires only auth-conf");
    }
    UserGroupInformation login = UserGroupInformation.getLoginUser();
    if (!proofPrincipal.equals(login.getUserName())) {
      throw new IOException("controlled GSS proof login changed");
    }
    try {
      return login.doAs((PrivilegedExceptionAction<IOStreamPair>) () ->
          proofGssHandshake(peer, underlyingOut, underlyingIn, saslProps));
    } catch (InterruptedException error) {
      Thread.currentThread().interrupt();
      InterruptedIOException failure = new InterruptedIOException(
          "controlled GSS handshake interrupted");
      failure.initCause(error);
      throw failure;
    }
  }

  private IOStreamPair proofGssHandshake(Peer peer, OutputStream underlyingOut,
      InputStream underlyingIn, Map<String, String> originalProps) throws IOException {
    DataInputStream in = new DataInputStream(underlyingIn);
    DataOutputStream out = new DataOutputStream(underlyingOut);
    long deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(PROOF_TIMEOUT_MILLIS);
    int[] admittedBytes = {0};
    SaslParticipant sasl = null;
    boolean published = false;
    try {
      proofDeadline(peer, deadline);
      if (in.readInt() != SASL_TRANSFER_MAGIC_NUMBER) {
        throw new IOException("invalid controlled GSS transfer magic");
      }
      Map<String, String> props = new TreeMap<>(originalProps);
      props.put(Sasl.QOP, "auth-conf");
      props.put(Sasl.SERVER_AUTH, "true");
      CallbackHandler authorizer = callbacks -> {
        if (callbacks.length != 1 || !(callbacks[0] instanceof AuthorizeCallback)) {
          throw new UnsupportedCallbackException(callbacks.length == 0 ? null : callbacks[0],
              "controlled GSS proof accepts only authorization callback");
        }
        AuthorizeCallback authorization = (AuthorizeCallback) callbacks[0];
        String authentication = authorization.getAuthenticationID();
        String requested = authorization.getAuthorizationID();
        if (!proofAllowedClients.contains(authentication) || !authentication.equals(requested)) {
          authorization.setAuthorized(false);
          throw new IOException("controlled GSS proof client identity refused");
        }
        authorization.setAuthorized(true);
        authorization.setAuthorizedID(authentication);
      };
      sasl = SaslParticipant.createServerGssParticipant(props, authorizer,
          proofProtocol, proofServerName);
      for (int round = 1; round <= PROOF_MAX_ROUNDS; round++) {
        proofDeadline(peer, deadline);
        DataTransferEncryptorMessageProto message = proofReadFrame(in, admittedBytes);
        if (message.getStatus() != DataTransferEncryptorStatus.SUCCESS
            || message.getCipherOptionCount() != 0 || message.hasHandshakeSecret()) {
          throw new IOException("controlled GSS proof refuses status/cipher/QOP override");
        }
        byte[] response = sasl.evaluateChallengeOrResponse(message.getPayload().toByteArray());
        boolean complete = sasl.isComplete();
        if (complete && (response != null && response.length != 0)) {
          throw new IOException("unexpected controlled GSS final response");
        }
        if (complete) {
          try {
            proofTokenMacMetadata();
          } catch (Exception error) {
            throw new IOException("controlled GSS proof MAC metadata refused", error);
          }
          checkSaslComplete(sasl, props);
          if (!"auth-conf".equals(sasl.getNegotiatedQop())) {
            throw new IOException("controlled GSS proof negotiated insufficient protection");
          }
        }
        proofDeadline(peer, deadline);
        proofWriteFrame(out, response, admittedBytes);
        if (complete) {
          negotiatedQOP = sasl.getNegotiatedQop();
          LOG.info("PRISENA_GSS_PROOF_V1 completed=true rounds={} mechanism=GSSAPI implementation={} qop={} rawCipher=false acceptor={}",
              round, sasl.proofImplementation(), negotiatedQOP, proofPrincipal);
          peer.setReadTimeout(dnConf.getSocketTimeout());
          peer.setWriteTimeout(dnConf.getSocketWriteTimeout());
          IOStreamPair streams = sasl.createStreamPair(out, in);
          published = true;
          return streams;
        }
      }
      throw new IOException("controlled GSS proof round limit exceeded");
    } catch (IOException error) {
      // No incoming token, GSS buffer, keytab or exception chain is reflected to the peer.
      try {
        proofDeadline(peer, deadline);
        proofWriteErrorFrame(out, admittedBytes);
      } catch (IOException cleanupError) {
        error.addSuppressed(cleanupError);
      }
      throw error;
    } finally {
      if (!published && sasl != null) {
        try {
          sasl.proofDispose();
        } catch (SaslException cleanupError) {
          LOG.warn("PRISENA_GSS_PROOF_V1 unpublishedContextDisposeFailed=true");
        }
      }
    }
  }

  private static void proofDeadline(Peer peer, long deadline) throws IOException {
    long remaining = deadline - System.nanoTime();
    if (remaining <= 0) {
      throw new IOException("controlled GSS handshake deadline exceeded");
    }
    int millis = (int) Math.max(1, TimeUnit.NANOSECONDS.toMillis(remaining));
    peer.setReadTimeout(millis);
    peer.setWriteTimeout(millis);
  }

  private static void proofAdmitBytes(int length, int[] total) throws IOException {
    // Charge a conservative five bytes for each delimiter on both directions.
    if (length <= 0 || length > PROOF_MAX_FRAME
        || length + 5 > PROOF_MAX_BYTES - total[0]) {
      throw new IOException("controlled GSS handshake frame/aggregate bound exceeded");
    }
    total[0] += length + 5;
  }

  private static DataTransferEncryptorMessageProto proofReadFrame(
      DataInputStream in, int[] total) throws IOException {
    int length = 0;
    for (int index = 0; index < 5; index++) {
      int value = in.readUnsignedByte();
      if (index == 4 && (value & 0xf0) != 0) {
        throw new IOException("controlled GSS invalid frame delimiter");
      }
      length |= (value & 0x7f) << (index * 7);
      if ((value & 0x80) == 0) {
        if (index > 0 && value == 0) {
          throw new IOException("controlled GSS noncanonical frame delimiter");
        }
        proofAdmitBytes(length, total);
        byte[] payload = new byte[length];
        in.readFully(payload);
        return DataTransferEncryptorMessageProto.parseFrom(payload);
      }
    }
    throw new IOException("controlled GSS overlong frame delimiter");
  }

  private static void proofWriteFrame(DataOutputStream out, byte[] response,
      int[] total) throws IOException {
    byte[] payload = response == null ? new byte[0] : response;
    if (payload.length > PROOF_MAX_FRAME - 16) {
      throw new IOException("controlled GSS response bound exceeded");
    }
    DataTransferEncryptorMessageProto message = DataTransferEncryptorMessageProto.newBuilder()
        .setStatus(DataTransferEncryptorStatus.SUCCESS)
        .setPayload(ByteString.copyFrom(payload)).build();
    proofAdmitBytes(message.getSerializedSize(), total);
    message.writeDelimitedTo(out);
    out.flush();
  }

  private static void proofWriteErrorFrame(DataOutputStream out, int[] total)
      throws IOException {
    DataTransferEncryptorMessageProto message = DataTransferEncryptorMessageProto.newBuilder()
        .setStatus(DataTransferEncryptorStatus.ERROR)
        .setMessage("controlled GSS proof handshake refused").build();
    proofAdmitBytes(message.getSerializedSize(), total);
    message.writeDelimitedTo(out);
    out.flush();
  }

  private static void proofTokenMacMetadata() throws Exception {
    Field algorithm = SecretManager.class.getDeclaredField("selectedAlgorithm");
    Field length = SecretManager.class.getDeclaredField("selectedLength");
    algorithm.setAccessible(true);
    length.setAccessible(true);
    Object selected = algorithm.get(null);
    int bits = length.getInt(null);
    byte[] publicMessage = "prisena-public-token-mac-proof".getBytes(StandardCharsets.UTF_8);
    SecretKeySpec publicKey = new SecretKeySpec(new byte[32], "HmacSHA256");
    byte[] observed = SecretManager.createPassword(publicMessage, publicKey);
    javax.crypto.Mac reference = javax.crypto.Mac.getInstance("HmacSHA256");
    reference.init(publicKey);
    if (!"HmacSHA256".equals(selected) || bits != 256
        || !MessageDigest.isEqual(observed, reference.doFinal(publicMessage))) {
      throw new IOException("controlled GSS proof token MAC is not HmacSHA256/256");
    }
    LOG.info("PRISENA_GSS_PROOF_V1 tokenMac={} keyBits={} publicVectorVerified=true outputBytes={}",
        selected, bits, observed.length);
  }

  private static String proofOrigin(Class<?> type) {
    return String.valueOf(type.getProtectionDomain().getCodeSource().getLocation());
  }

  private static String proofClassSha(Class<?> type) throws Exception {
    MessageDigest digest = MessageDigest.getInstance("SHA-256");
    String path = "/" + type.getName().replace('.', '/') + ".class";
    try (InputStream source = type.getResourceAsStream(path)) {
      if (source == null) {
        throw new IOException("controlled GSS proof class resource missing");
      }
      byte[] buffer = new byte[8192];
      int total = 0;
      int read;
      while ((read = source.read(buffer)) != -1) {
        total += read;
        if (total > 2 * 1024 * 1024) {
          throw new IOException("controlled GSS proof class resource bound exceeded");
        }
        digest.update(buffer, 0, read);
      }
    }
    StringBuilder result = new StringBuilder(64);
    for (byte value : digest.digest()) {
      result.append(String.format("%02x", value & 0xff));
    }
    return result.toString();
  }

  /**
   * Sends a SASL negotiation message indicating an invalid key error.
   *
   * @param out stream to receive message
   * @param message to send
   * @throws IOException for any error
   */
  private static void sendInvalidKeySaslErrorMessage(DataOutputStream out,
      String message) throws IOException {
    sendSaslMessage(out, DataTransferEncryptorStatus.ERROR_UNKNOWN_KEY, null,
        message);
  }

  /**
   * Sends a SASL negotiation message indicating an invalid token error.
   *
   * @param out     stream to receive message
   * @param message to send
   * @throws IOException for any error
   */
  private static void sendInvalidTokenSaslErrorMessage(DataOutputStream out,
      String message) throws IOException {
    sendSaslMessage(out, DataTransferEncryptorStatus.ERROR, null, message, null, true);
  }
}
