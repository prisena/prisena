import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.security.Provider;
import java.security.Security;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Enumeration;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.logging.LogManager;
import javax.security.auth.callback.Callback;
import javax.security.auth.callback.CallbackHandler;
import javax.security.auth.callback.NameCallback;
import javax.security.auth.callback.PasswordCallback;
import javax.security.auth.callback.UnsupportedCallbackException;
import javax.security.sasl.AuthorizeCallback;
import javax.security.sasl.RealmCallback;
import javax.security.sasl.RealmChoiceCallback;
import javax.security.sasl.Sasl;
import javax.security.sasl.SaslClient;
import javax.security.sasl.SaslClientFactory;
import javax.security.sasl.SaslException;
import javax.security.sasl.SaslServer;
import javax.security.sasl.SaslServerFactory;

/** Synthetic local-only provider experiment. No sockets, GSS login or cache access. */
public final class ProvidersProbe {
  private static final String USER = "prisena-synthetic-user";
  private static final String REALM = "PRISENA.SYNTHETIC";
  private static final String PASSWORD = "synthetic-probe-not-a-real-credential";
  private static final byte[] EMPTY = new byte[0];
  private static final byte[] PAYLOAD =
      "prisena deterministic synthetic SASL payload".getBytes(StandardCharsets.UTF_8);

  private ProvidersProbe() {}

  private static final class SyntheticCallbacks implements CallbackHandler {
    @Override
    public void handle(Callback[] callbacks) throws IOException, UnsupportedCallbackException {
      for (Callback callback : callbacks) {
        if (callback instanceof NameCallback) {
          ((NameCallback) callback).setName(USER);
        } else if (callback instanceof PasswordCallback) {
          ((PasswordCallback) callback).setPassword(PASSWORD.toCharArray());
        } else if (callback instanceof RealmCallback) {
          RealmCallback realm = (RealmCallback) callback;
          realm.setText(realm.getDefaultText() == null ? REALM : realm.getDefaultText());
        } else if (callback instanceof RealmChoiceCallback) {
          ((RealmChoiceCallback) callback).setSelectedIndex(0);
        } else if (callback instanceof AuthorizeCallback) {
          AuthorizeCallback auth = (AuthorizeCallback) callback;
          auth.setAuthorized(USER.equals(auth.getAuthenticationID())
              && USER.equals(auth.getAuthorizationID()));
          if (auth.isAuthorized()) {
            auth.setAuthorizedID(USER);
          }
        } else {
          throw new UnsupportedCallbackException(callback);
        }
      }
    }
  }

  private static Map<String, String> properties(String qop, String cipher) {
    Map<String, String> props = new LinkedHashMap<>();
    props.put(Sasl.QOP, qop);
    props.put(Sasl.SERVER_AUTH, "true");
    props.put(Sasl.MAX_BUFFER, "4096");
    props.put("com.sun.security.sasl.digest.realm", REALM);
    if (!cipher.isEmpty()) {
      props.put("com.sun.security.sasl.digest.cipher", cipher);
    }
    return props;
  }

  private static Map<String, Object> base(String mode) {
    Map<String, Object> out = new LinkedHashMap<>();
    out.put("mode", mode);
    out.put("javaRuntimeVersion", System.getProperty("java.runtime.version"));
    out.put("javaVendor", System.getProperty("java.vendor"));
    out.put("osArch", System.getProperty("os.arch"));
    out.put("syntheticOnly", true);
    out.put("gssCredentialAcquisitionAttempted", false);
    out.put("hdfsInteroperabilityProven", false);
    return out;
  }

  private static Map<String, Object> providers() {
    Map<String, Object> out = base("providers");
    initializeHadoopSasl(out);
    List<Object> providerRows = new ArrayList<>();
    for (Provider provider : Security.getProviders()) {
      Map<String, Object> row = new LinkedHashMap<>();
      row.put("provider", provider.getName());
      row.put("version", provider.getVersionStr());
      Set<String> clients = new TreeSet<>();
      Set<String> servers = new TreeSet<>();
      for (Provider.Service service : provider.getServices()) {
        if ("SaslClientFactory".equals(service.getType())) {
          clients.add(service.getAlgorithm());
        } else if ("SaslServerFactory".equals(service.getType())) {
          servers.add(service.getAlgorithm());
        }
      }
      row.put("clientAlgorithms", clients);
      row.put("serverAlgorithms", servers);
      providerRows.add(row);
    }
    out.put("providers", providerRows);
    out.put("clientFactories", clientFactories(Collections.emptyMap()));
    out.put("serverFactories", serverFactories(Collections.emptyMap()));
    out.put("authConfClientFactories", clientFactories(properties("auth-conf", "")));
    out.put("authConfServerFactories", serverFactories(properties("auth-conf", "")));
    return out;
  }

  private static void initializeHadoopSasl(Map<String, Object> out) {
    try {
      Class<?> configuration = Class.forName("org.apache.hadoop.conf.Configuration");
      Object empty = configuration.getConstructor(boolean.class).newInstance(false);
      Class.forName("org.apache.hadoop.security.SaslRpcServer")
          .getMethod("init", configuration).invoke(null, empty);
      out.put("hadoopSaslServerInitialized", true);
    } catch (ReflectiveOperationException | RuntimeException error) {
      out.put("hadoopSaslServerInitialized", false);
      out.put("hadoopSaslInitializationError", errorType(error));
    }
  }

  private static List<Object> clientFactories(Map<String, String> props) {
    List<Object> rows = new ArrayList<>();
    Enumeration<SaslClientFactory> factories = Sasl.getSaslClientFactories();
    while (factories.hasMoreElements()) {
      SaslClientFactory factory = factories.nextElement();
      Map<String, Object> row = new LinkedHashMap<>();
      row.put("class", factory.getClass().getName());
      row.put("mechanisms", Arrays.asList(factory.getMechanismNames(props)));
      rows.add(row);
    }
    return rows;
  }

  private static List<Object> serverFactories(Map<String, String> props) {
    List<Object> rows = new ArrayList<>();
    Enumeration<SaslServerFactory> factories = Sasl.getSaslServerFactories();
    while (factories.hasMoreElements()) {
      SaslServerFactory factory = factories.nextElement();
      Map<String, Object> row = new LinkedHashMap<>();
      row.put("class", factory.getClass().getName());
      row.put("mechanisms", Arrays.asList(factory.getMechanismNames(props)));
      rows.add(row);
    }
    return rows;
  }

  private static Throwable actualCause(Throwable error) {
    while (error instanceof InvocationTargetException && error.getCause() != null) {
      error = error.getCause();
    }
    return error;
  }

  private static Map<String, Object> errorType(Throwable error) {
    Throwable cause = actualCause(error);
    Map<String, Object> out = new LinkedHashMap<>();
    out.put("class", cause.getClass().getName());
    out.put("messageOmitted", true);
    return out;
  }

  private static String negotiatedCipher(Object participant) {
    for (Class<?> type = participant.getClass(); type != null; type = type.getSuperclass()) {
      try {
        Field field = type.getDeclaredField("negotiatedCipher");
        field.setAccessible(true);
        Object result = field.get(participant);
        if (result == null) {
          return "none";
        }
        String value = result.toString();
        return Arrays.asList("3des", "des", "rc4", "rc4-40", "rc4-56").contains(value)
            ? value : "unclassified";
      } catch (NoSuchFieldException error) {
        // Walk only this known metadata field; never inspect credential fields.
      } catch (ReflectiveOperationException | RuntimeException error) {
        return "unobservable";
      }
    }
    return "notExposed";
  }

  private static Map<String, Object> handshake(String mechanism, String qop, String cipher) {
    Map<String, Object> out = base("handshake");
    out.put("requestedMechanism", mechanism);
    out.put("requestedQop", qop);
    out.put("requestedCipher", cipher.isEmpty() ? "providerDefault" : cipher);
    initializeHadoopSasl(out);
    if (Arrays.asList("GSSAPI", "GS2-KRB5", "GSS-SPNEGO", "SPNEGO", "KRB5")
        .contains(mechanism)) {
      out.put("status", "notAttemptedRequiresExplicitKerberosCredentials");
      out.put("tokenOnlyRoute", false);
      return out;
    }
    SaslClient client = null;
    SaslServer server = null;
    try {
      Map<String, String> props = properties(qop, cipher);
      client = Sasl.createSaslClient(new String[] {mechanism}, USER, "hdfs", "0", props,
          new SyntheticCallbacks());
      out.put("clientCreated", client != null);
      server = Sasl.createSaslServer(mechanism, "hdfs", "0", props,
          new SyntheticCallbacks());
      out.put("serverCreated", server != null);
      if (client == null || server == null) {
        out.put("status", "noMatchingClientOrServerForRequestedQop");
        return out;
      }
      byte[] response = client.hasInitialResponse() ? client.evaluateChallenge(EMPTY) : EMPTY;
      int exchanges = 0;
      while (!client.isComplete() || !server.isComplete()) {
        if (++exchanges > 8) {
          throw new SaslException("bounded exchange limit");
        }
        byte[] challenge = server.isComplete() ? EMPTY : server.evaluateResponse(response);
        if (!client.isComplete()) {
          response = client.evaluateChallenge(challenge == null ? EMPTY : challenge);
        }
      }
      out.put("exchanges", exchanges);
      out.put("selectedMechanism", client.getMechanismName());
      out.put("clientQop", client.getNegotiatedProperty(Sasl.QOP));
      out.put("serverQop", server.getNegotiatedProperty(Sasl.QOP));
      out.put("clientCipher", negotiatedCipher(client));
      out.put("serverCipher", negotiatedCipher(server));
      out.put("cipherObservation", "knownMetadataFieldReflectionSyntheticObjectsOnly");
      out.put("negotiatedStrength", client.getNegotiatedProperty(Sasl.STRENGTH));
      boolean privateQop = "auth-conf".equals(client.getNegotiatedProperty(Sasl.QOP))
          && "auth-conf".equals(server.getNegotiatedProperty(Sasl.QOP));
      out.put("requiredAuthConf", privateQop);
      out.put("modernAdmission", false);
      if (!privateQop) {
        out.put("status", "completedButInsufficientQop");
        return out;
      }
      byte[] wrapped = client.wrap(PAYLOAD, 0, PAYLOAD.length);
      byte[] plain = server.unwrap(wrapped, 0, wrapped.length);
      out.put("roundTripEqual", Arrays.equals(plain, PAYLOAD));
      byte[] tampered = client.wrap(PAYLOAD, 0, PAYLOAD.length);
      tampered[0] ^= 1;
      try {
        byte[] result = server.unwrap(tampered, 0, tampered.length);
        out.put("tamperRejected", result.length == 0);
        out.put("tamperDeliveredByteCount", result.length);
      } catch (SaslException error) {
        out.put("tamperRejected", true);
        out.put("tamperError", errorType(error));
      }
      out.put("status", "negotiatedAuthConfSyntheticControlOnly");
    } catch (SaslException | RuntimeException error) {
      out.put("status", "creationOrNegotiationFailed");
      out.put("error", errorType(error));
    } finally {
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

  private static Map<String, Object> hadoopFactory(String expected) {
    Map<String, Object> out = base("hadoopFactory");
    initializeHadoopSasl(out);
    out.put("requestedMechanism", expected);
    try {
      Class<?> factory = Class.forName("org.apache.hadoop.security.SaslMechanismFactory");
      String selected = (String) factory.getMethod("getMechanism").invoke(null);
      out.put("selectedMechanism", selected);
      out.put("overrideObserved", expected.equals(selected));
      Class<?> authMethod = Class.forName("org.apache.hadoop.security.SaslRpcServer$AuthMethod");
      Object token = authMethod.getField("TOKEN").get(null);
      out.put("nameNodeTokenMechanism",
          authMethod.getMethod("getMechanismName").invoke(token));
      Class<?> participant = Class.forName(
          "org.apache.hadoop.hdfs.protocol.datatransfer.sasl.SaslParticipant");
      Field mechanisms = participant.getDeclaredField("MECHANISM_ARRAY");
      mechanisms.setAccessible(true);
      out.put("dataTransferMechanisms", Arrays.asList((String[]) mechanisms.get(null)));
      Method clientFactory = participant.getDeclaredMethod("createClientSaslParticipant",
          String.class, Map.class, CallbackHandler.class);
      Method serverFactory = participant.getDeclaredMethod("createServerSaslParticipant",
          Map.class, CallbackHandler.class);
      clientFactory.setAccessible(true);
      serverFactory.setAccessible(true);
      if ("GSSAPI".equals(selected)) {
        out.put("status", "mechanismSelectedButKerberosHandshakeNotAttempted");
      } else {
        invokeHadoopParticipant(out, "client", clientFactory,
            new Object[] {USER, properties("auth-conf", ""), new SyntheticCallbacks()});
        invokeHadoopParticipant(out, "server", serverFactory,
            new Object[] {properties("auth-conf", ""), new SyntheticCallbacks()});
        out.put("status", "factorySelectionObservedNoHdfsConnection");
      }
    } catch (ReflectiveOperationException | RuntimeException error) {
      out.put("status", "factoryObservationFailed");
      out.put("error", errorType(error));
    }
    return out;
  }

  private static void invokeHadoopParticipant(Map<String, Object> out, String side,
      Method method, Object[] arguments) {
    try {
      Object participant = method.invoke(null, arguments);
      out.put(side + "ParticipantCreated", participant != null);
    } catch (ReflectiveOperationException | RuntimeException error) {
      out.put(side + "ParticipantCreated", false);
      out.put(side + "ParticipantError", errorType(error));
    }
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
    Map<String, Object> result;
    if (args.length == 1 && "providers".equals(args[0])) {
      result = providers();
    } else if (args.length >= 2 && args.length <= 4 && "handshake".equals(args[0])) {
      result = handshake(args[1], args.length > 2 ? args[2] : "auth-conf",
          args.length > 3 ? args[3] : "");
    } else if (args.length == 2 && "hadoop-factory".equals(args[0])) {
      result = hadoopFactory(args[1]);
    } else {
      result = base("invalidArguments");
      result.put("status", "rejected");
      System.out.println(json(result));
      System.exit(64);
      return;
    }
    System.out.println(json(result));
  }
}
