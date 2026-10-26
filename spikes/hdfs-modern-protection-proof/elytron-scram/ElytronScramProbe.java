import java.io.IOException;
import java.lang.reflect.Constructor;
import java.nio.charset.StandardCharsets;
import java.security.Security;
import java.util.ArrayList;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.logging.LogManager;
import javax.security.auth.callback.Callback;
import javax.security.auth.callback.CallbackHandler;
import javax.security.auth.callback.NameCallback;
import javax.security.auth.callback.PasswordCallback;
import javax.security.auth.callback.UnsupportedCallbackException;
import javax.security.sasl.AuthorizeCallback;
import javax.security.sasl.Sasl;
import javax.security.sasl.SaslClient;
import javax.security.sasl.SaslException;
import javax.security.sasl.SaslServer;
import org.wildfly.security.auth.callback.CredentialCallback;
import org.wildfly.security.credential.PasswordCredential;
import org.wildfly.security.password.WildFlyElytronPasswordProvider;
import org.wildfly.security.password.interfaces.ClearPassword;
import org.wildfly.security.sasl.scram.WildFlyElytronSaslScramProvider;

/** Synthetic authentication-only experiment; no custom cryptography or network. */
public final class ElytronScramProbe {
  private static final String USER = Base64.getEncoder().encodeToString(
      "synthetic-token-identifier".getBytes(StandardCharsets.UTF_8));
  private static final String UNKNOWN_USER = Base64.getEncoder().encodeToString(
      "synthetic-unknown-identifier".getBytes(StandardCharsets.UTF_8));
  private static final char[] PASSWORD = Base64.getEncoder().encodeToString(
      "synthetic-token-password-not-real".getBytes(StandardCharsets.UTF_8)).toCharArray();
  private static final byte[] EMPTY = new byte[0];
  private static final byte[] PAYLOAD = "synthetic-public-payload".getBytes(StandardCharsets.UTF_8);

  private ElytronScramProbe() {}

  private static final class Trace {
    final List<Object> batches = new ArrayList<>();
    boolean passwordWithoutNameInBatch;
    boolean serverPasswordWithoutNameInBatch;

    void record(String side, Callback[] callbacks) throws IOException {
      if (callbacks.length > 8 || batches.size() >= 32) {
        throw new IOException("synthetic callback observation limit");
      }
      List<String> names = new ArrayList<>();
      boolean hasName = false;
      boolean hasPassword = false;
      for (Callback callback : callbacks) {
        names.add(callback.getClass().getSimpleName());
        hasName |= callback instanceof NameCallback;
        hasPassword |= callback instanceof PasswordCallback;
      }
      passwordWithoutNameInBatch |= hasPassword && !hasName;
      serverPasswordWithoutNameInBatch |= side.startsWith("server") && hasPassword && !hasName;
      Map<String, Object> batch = new LinkedHashMap<>();
      batch.put("side", side);
      batch.put("types", names);
      batch.put("passwordWithoutNameInSameBatch", hasPassword && !hasName);
      batches.add(batch);
    }
  }

  private static final class SyntheticHandler implements CallbackHandler {
    final boolean server;
    final boolean adaptCredential;
    final String user;
    final char[] password;
    final Trace trace;
    String currentName;

    SyntheticHandler(boolean server, boolean adaptCredential, String user,
        char[] password, Trace trace) {
      this.server = server;
      this.adaptCredential = adaptCredential;
      this.user = user;
      this.password = password;
      this.trace = trace;
    }

    @Override
    public void handle(Callback[] callbacks) throws IOException, UnsupportedCallbackException {
      trace.record(server ? "server" : "client", callbacks);
      for (Callback callback : callbacks) {
        if (callback instanceof NameCallback) {
          NameCallback name = (NameCallback) callback;
          currentName = server ? name.getDefaultName() : user;
          if (server && !USER.equals(currentName)) {
            throw new IOException("synthetic unknown identity");
          }
          name.setName(currentName);
        } else if (callback instanceof PasswordCallback) {
          if (server && !USER.equals(currentName)) {
            throw new IOException("synthetic password identity unavailable");
          }
          ((PasswordCallback) callback).setPassword(password.clone());
        } else if (callback instanceof AuthorizeCallback) {
          AuthorizeCallback auth = (AuthorizeCallback) callback;
          auth.setAuthorized(USER.equals(auth.getAuthenticationID())
              && USER.equals(auth.getAuthorizationID()));
          if (auth.isAuthorized()) {
            auth.setAuthorizedID(USER);
          }
        } else if (callback instanceof CredentialCallback && adaptCredential) {
          CredentialCallback credential = (CredentialCallback) callback;
          if (!credential.isCredentialTypeSupported(PasswordCredential.class,
              ClearPassword.ALGORITHM_CLEAR)) {
            throw new UnsupportedCallbackException(callback);
          }
          credential.setCredential(new PasswordCredential(
              ClearPassword.createRaw(ClearPassword.ALGORITHM_CLEAR, password.clone())));
        } else {
          // Includes ChannelBindingCallback: no TLS or invented binding exists.
          // Unsupported CredentialCallback lets Elytron try its public fallback.
          throw new UnsupportedCallbackException(callback);
        }
      }
    }
  }

  private static CallbackHandler originalHadoopGroupingOnly(Trace trace) throws Exception {
    Class<?> configuration = Class.forName("org.apache.hadoop.conf.Configuration");
    Object emptyConfiguration = configuration.getConstructor(boolean.class).newInstance(false);
    Class<?> secretManager = Class.forName("org.apache.hadoop.security.token.SecretManager");
    Class<?> connection = Class.forName("org.apache.hadoop.ipc.Server$Connection");
    Class<?> handler = Class.forName(
        "org.apache.hadoop.security.SaslRpcServer$SaslDigestCallbackHandler");
    Constructor<?> constructor = handler.getConstructor(secretManager, connection, configuration);
    CallbackHandler delegate = (CallbackHandler) constructor.newInstance(null, null,
        emptyConfiguration);
    return callbacks -> {
      trace.record("server-originalHadoopGroupingOnly", callbacks);
      delegate.handle(callbacks);
    };
  }

  private static Map<String, Object> errorType(Throwable error) {
    Map<String, Object> out = new LinkedHashMap<>();
    out.put("class", error.getClass().getName());
    if (error.getCause() != null) {
      out.put("causeClass", error.getCause().getClass().getName());
    }
    List<String> causes = new ArrayList<>();
    Throwable cause = error;
    for (int depth = 0; depth < 4 && cause != null; depth++) {
      causes.add(cause.getClass().getName());
      cause = cause.getCause();
    }
    out.put("causeClasses", causes);
    out.put("messageOmitted", true);
    return out;
  }

  private static Object effectiveQop(Object rawQop) {
    // Hadoop 3.5.0 DataTransferSaslUtil.checkSaslComplete treats null as auth.
    return rawQop == null ? "auth" : rawQop;
  }

  private static void probeWrap(Map<String, Object> out, String side,
      SaslClient client, SaslServer server) {
    try {
      byte[] result = client != null ? client.wrap(PAYLOAD, 0, PAYLOAD.length)
          : server.wrap(PAYLOAD, 0, PAYLOAD.length);
      out.put(side + "WrapAvailable", true);
      out.put(side + "WrapReturnedBytes", result.length);
    } catch (SaslException | RuntimeException error) {
      out.put(side + "WrapAvailable", false);
      out.put(side + "WrapError", errorType(error));
    }
    try {
      byte[] result = client != null ? client.unwrap(PAYLOAD, 0, PAYLOAD.length)
          : server.unwrap(PAYLOAD, 0, PAYLOAD.length);
      out.put(side + "UnwrapAvailable", true);
      out.put(side + "UnwrapReturnedBytes", result.length);
    } catch (SaslException | RuntimeException error) {
      out.put(side + "UnwrapAvailable", false);
      out.put(side + "UnwrapError", errorType(error));
    }
  }

  private static Map<String, Object> run(String handlerMode, String scenario,
      String requestedQop) {
    Map<String, Object> out = new LinkedHashMap<>();
    out.put("artifact", "org.wildfly.security:wildfly-elytron-sasl-scram:2.6.0.Final");
    out.put("mechanism", "SCRAM-SHA-256");
    out.put("handlerMode", handlerMode);
    out.put("scenario", scenario);
    out.put("requestedQop", requestedQop);
    out.put("javaRuntimeVersion", System.getProperty("java.runtime.version"));
    out.put("javaVendor", System.getProperty("java.vendor"));
    out.put("tlsPresent", false);
    out.put("channelBindingSupplied", false);
    out.put("syntheticOnly", true);
    out.put("realTokenValidationAttempted", false);
    out.put("gssCredentialAcquisitionAttempted", false);
    out.put("privacyAdmission", false);
    out.put("hdfsInteroperabilityProven", false);
    out.put("callbackValuesOmitted", true);
    out.put("originalHadoopHandlerFullIntegrationProven", false);
    Trace trace = new Trace();
    SaslClient client = null;
    SaslServer server = null;
    try {
      Security.addProvider(WildFlyElytronSaslScramProvider.getInstance());
      Security.addProvider(WildFlyElytronPasswordProvider.getInstance());
      out.put("scramProvider", WildFlyElytronSaslScramProvider.getInstance().getName());
      out.put("passwordProvider", WildFlyElytronPasswordProvider.getInstance().getName());
      Map<String, String> props = new LinkedHashMap<>();
      props.put(Sasl.QOP, requestedQop);
      props.put(Sasl.MAX_BUFFER, "4096");
      String clientUser = "wrong-authn".equals(scenario) ? UNKNOWN_USER : USER;
      String authz = "wrong-authz".equals(scenario) ? UNKNOWN_USER : USER;
      char[] clientPassword = "wrong-password".equals(scenario)
          ? "synthetic-wrong-password".toCharArray() : PASSWORD.clone();
      boolean adapted = "credential-adapter".equals(handlerMode);
      CallbackHandler clientHandler = new SyntheticHandler(false, adapted, clientUser,
          clientPassword, trace);
      CallbackHandler serverHandler;
      if ("hadoop-original-grouping-only".equals(handlerMode)) {
        serverHandler = originalHadoopGroupingOnly(trace);
        out.put("originalHadoopHandlerAttempted", true);
        out.put("originalHadoopContext", "nullTransportAndSecretManagerGroupingDiagnosticOnly");
      } else {
        serverHandler = new SyntheticHandler(true, adapted, USER, PASSWORD.clone(), trace);
        out.put("originalHadoopHandlerAttempted", false);
      }
      client = Sasl.createSaslClient(new String[] {"SCRAM-SHA-256"}, authz, "hdfs", "0",
          props, clientHandler);
      out.put("clientCreated", client != null);
      server = Sasl.createSaslServer("SCRAM-SHA-256", "hdfs", "0", props, serverHandler);
      out.put("serverCreated", server != null);
      if (client == null || server == null) {
        out.put("status", "noMatchingFactory");
        return out;
      }
      byte[] response = client.hasInitialResponse() ? client.evaluateChallenge(EMPTY) : EMPTY;
      int exchanges = 0;
      while (!client.isComplete() || !server.isComplete()) {
        if (++exchanges > 8) {
          throw new SaslException("synthetic bounded exchange limit");
        }
        byte[] challenge = server.isComplete() ? EMPTY : server.evaluateResponse(response);
        if ((response != null && response.length > 4096)
            || (challenge != null && challenge.length > 4096)) {
          throw new SaslException("synthetic exchange byte observation limit");
        }
        if (!client.isComplete()) {
          response = client.evaluateChallenge(challenge == null ? EMPTY : challenge);
        }
      }
      out.put("exchanges", exchanges);
      out.put("authenticationComplete", true);
      out.put("clientRawQop", client.getNegotiatedProperty(Sasl.QOP));
      out.put("serverRawQop", server.getNegotiatedProperty(Sasl.QOP));
      out.put("clientEffectiveQop", effectiveQop(client.getNegotiatedProperty(Sasl.QOP)));
      out.put("serverEffectiveQop", effectiveQop(server.getNegotiatedProperty(Sasl.QOP)));
      probeWrap(out, "client", client, null);
      probeWrap(out, "server", null, server);
      out.put("status", "authenticationOnlyNoTlsOrSaslPayloadProtection");
    } catch (Exception | LinkageError error) {
      out.put("status", "creationOrAuthenticationFailed");
      out.put("authenticationComplete", false);
      out.put("error", errorType(error));
    } finally {
      out.put("callbackBatches", trace.batches);
      out.put("passwordCallbackWithoutNameInSameBatchObserved", trace.passwordWithoutNameInBatch);
      out.put("serverPasswordCallbackWithoutNameInSameBatchObserved",
          trace.serverPasswordWithoutNameInBatch);
      try {
        if (client != null) {
          client.dispose();
        }
        if (server != null) {
          server.dispose();
        }
      } catch (SaslException error) {
        out.put("disposeError", errorType(error));
      }
    }
    return out;
  }

  private static String quote(String value) {
    StringBuilder out = new StringBuilder("\"");
    for (int i = 0; i < value.length(); i++) {
      char c = value.charAt(i);
      if (c == '\\' || c == '"') {
        out.append('\\').append(c);
      } else if (c < 32) {
        out.append(String.format("\\u%04x", (int) c));
      } else {
        out.append(c);
      }
    }
    return out.append('"').toString();
  }

  private static String json(Object value) {
    if (value == null) {
      return "null";
    }
    if (value instanceof Boolean || value instanceof Number) {
      return value.toString();
    }
    if (value instanceof Map<?, ?>) {
      List<String> parts = new ArrayList<>();
      for (Map.Entry<?, ?> entry : ((Map<?, ?>) value).entrySet()) {
        parts.add(quote(entry.getKey().toString()) + ":" + json(entry.getValue()));
      }
      return "{" + String.join(",", parts) + "}";
    }
    if (value instanceof Iterable<?>) {
      List<String> parts = new ArrayList<>();
      for (Object item : (Iterable<?>) value) {
        parts.add(json(item));
      }
      return "[" + String.join(",", parts) + "]";
    }
    return quote(value.toString());
  }

  public static void main(String[] args) {
    LogManager.getLogManager().reset();
    System.setProperty("org.jboss.logging.provider", "jdk");
    if (args.length != 3
        || !("plain-password".equals(args[0]) || "credential-adapter".equals(args[0])
            || "hadoop-original-grouping-only".equals(args[0]))
        || !("positive".equals(args[1]) || "wrong-password".equals(args[1])
            || "wrong-authn".equals(args[1]) || "wrong-authz".equals(args[1]))
        || !("auth".equals(args[2]) || "auth-conf".equals(args[2]))) {
      System.out.println("{\"status\":\"invalidArguments\"}");
      System.exit(64);
      return;
    }
    System.out.println(json(run(args[0], args[1], args[2])));
  }
}
