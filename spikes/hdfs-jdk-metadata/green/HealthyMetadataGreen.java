import com.sun.security.jgss.ExtendedGSSContext;
import com.sun.security.jgss.InquireType;
import java.io.IOException;
import java.security.PrivilegedExceptionAction;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Map;
import javax.security.auth.Subject;
import javax.security.auth.callback.CallbackHandler;
import javax.security.auth.login.AppConfigurationEntry;
import javax.security.auth.login.Configuration;
import javax.security.auth.login.LoginContext;
import org.ietf.jgss.GSSContext;
import org.ietf.jgss.GSSCredential;
import org.ietf.jgss.GSSException;
import org.ietf.jgss.GSSManager;
import org.ietf.jgss.Oid;
import org.ietf.jgss.MessageProp;

/** One genuine same-context metadata/privacy positive; authored and unrun. */
public final class HealthyMetadataGreen {
    private static final String CLIENT = "metadata-client@PRISENA.METADATA.INVALID";
    private static final String ACCEPTOR = "metadata-service/fixture@PRISENA.METADATA.INVALID";
    private static final String MODULE = "com.sun.security.auth.module.Krb5LoginModule";
    private static final long HANDSHAKE_NANOS = 30_000_000_000L;
    private static final byte[] PUBLIC_MESSAGE = new byte[] {
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31};
    private static int calls;
    private static int tokenBytes;
    private static long deadline;

    private HealthyMetadataGreen() {}

    private static final class FixtureConfiguration extends Configuration {
        private final Map<String, String> options;
        FixtureConfiguration(String principal, String keytab, boolean initiator) {
            Map<String, String> selected = new HashMap<>();
            selected.put("principal", principal);
            selected.put("keyTab", keytab);
            selected.put("isInitiator", Boolean.toString(initiator));
            for (String name : new String[] {"useKeyTab", "storeKey", "doNotPrompt"}) {
                selected.put(name, "true");
            }
            for (String name : new String[] {"useTicketCache", "renewTGT", "refreshKrb5Config",
                    "tryFirstPass", "useFirstPass", "storePass", "debug"}) {
                selected.put(name, "false");
            }
            options = Map.copyOf(selected);
        }
        @Override public AppConfigurationEntry[] getAppConfigurationEntry(String name) {
            if (!"prisena-fixture".equals(name)) return null;
            return new AppConfigurationEntry[] {new AppConfigurationEntry(MODULE,
                    AppConfigurationEntry.LoginModuleControlFlag.REQUIRED, options)};
        }
    }

    private static <T> T as(Subject subject, PrivilegedExceptionAction<T> action) throws Exception {
        return Subject.doAs(subject, action);
    }

    private static void require(boolean condition, String fixedMessage) {
        if (!condition) throw new IllegalStateException(fixedMessage);
    }

    private static void processingCall() {
        require(System.nanoTime() < deadline, "handshake deadline exceeded");
        require(calls < 8, "GSS processing-call ceiling exceeded");
        calls++;
    }

    private static byte[] returnedToken(byte[] token) {
        require(System.nanoTime() < deadline, "handshake deadline exceeded");
        if (token != null) {
            require(token.length <= 65_536, "single GSS token ceiling exceeded");
            require(tokenBytes <= 524_288 - token.length, "aggregate GSS token ceiling exceeded");
            tokenBytes += token.length;
            require(token.length > 0, "unexpected empty returned GSS token");
        }
        return token;
    }

    private static void establish(Subject clientSubject, Subject acceptorSubject,
                                  GSSContext client, GSSContext acceptor) throws Exception {
        deadline = System.nanoTime() + HANDSHAKE_NANOS;
        processingCall();
        byte[] toAcceptor = returnedToken(as(clientSubject,
                () -> client.initSecContext(new byte[0], 0, 0)));
        while (true) {
            if (toAcceptor != null) {
                byte[] incoming = toAcceptor;
                processingCall();
                byte[] toClient = returnedToken(as(acceptorSubject,
                        () -> acceptor.acceptSecContext(incoming, 0, incoming.length)));
                toAcceptor = null;
                if (toClient != null) {
                    processingCall();
                    toAcceptor = returnedToken(as(clientSubject,
                            () -> client.initSecContext(toClient, 0, toClient.length)));
                }
            }
            if (client.isEstablished() && acceptor.isEstablished()) {
                require(toAcceptor == null, "unexpected output after establishment");
                return;
            }
            require(toAcceptor != null, "healthy GSS establishment stalled");
        }
    }

    private static void healthy(GSSContext context, boolean initiator, Oid kerberos) throws GSSException {
        require(context.isEstablished(), "context not established");
        require(context.isInitiator() == initiator, "actual context side differs");
        require(kerberos.equals(context.getMech()), "actual mechanism differs");
        require(CLIENT.equals(context.getSrcName().toString()), "actual client name differs");
        require(ACCEPTOR.equals(context.getTargName().toString()), "actual acceptor name differs");
        require(context.getMutualAuthState() && context.getConfState() && context.getIntegState()
                && context.getReplayDetState() && context.getSequenceDetState()
                && !context.getAnonymityState(), "actual required GSS services missing");
        // No acquiring getCredDelegState/getDelegCred or session-key inquiry.
    }

    private static int[] metadata(Subject subject, ExtendedGSSContext context) throws Exception {
        Object value = as(subject, () -> context.inquireSecContext(
                InquireType.PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1));
        require(value instanceof int[], "metadata is not the selected primitive array");
        int[] result = (int[]) value;
        require(result.length == 9, "metadata length differs");
        require(result[0] == 1 && result[1] == 1 && result[2] == 1, "metadata schema phase or side differs");
        require(result[3] == 20 && result[4] == 32, "actual protection key metadata differs");
        require(result[5] >= 0 && result[5] <= 2, "actual protection key role unknown");
        int stored = result[6];
        int effective = result[7];
        require((stored & ~0x3f) == 0 && (effective & ~0x3f) == 0, "metadata flag domain differs");
        require(result[8] == 0, "held delegated credential is present");
        int coherent = (stored & 0x33) | ((stored & 0x0c) != 0 ? 0x0c : 0)
                | (result[8] == 1 ? 0x01 : 0);
        require(effective == coherent, "stored and effective flags incoherent");
        require((effective & 0x3e) == 0x3e && (effective & 0x41) == 0, "actual effective services differ");
        require(((effective & 0x02) != 0) == context.getMutualAuthState()
                && ((effective & 0x04) != 0) == context.getReplayDetState()
                && ((effective & 0x08) != 0) == context.getSequenceDetState()
                && ((effective & 0x10) != 0) == context.getConfState()
                && ((effective & 0x20) != 0) == context.getIntegState()
                && ((effective & 0x40) != 0) == context.getAnonymityState(),
                "metadata and safe public effective services differ");
        return result;
    }

    private static void confidentialNormalMessage(MessageProp properties) {
        require(properties.getPrivacy() && properties.getQOP() == 0, "actual message privacy or QOP differs");
        require(!properties.isDuplicateToken() && !properties.isOldToken()
                && !properties.isUnseqToken() && !properties.isGapToken(),
                "normal message supplementary status differs");
    }

    public static void main(String[] args) {
        Subject clientSubject = new Subject();
        Subject acceptorSubject = new Subject();
        LoginContext clientLogin = null;
        LoginContext acceptorLogin = null;
        GSSCredential clientCredential = null;
        GSSCredential acceptorCredential = null;
        GSSContext client = null;
        GSSContext acceptor = null;
        boolean clientLoggedIn = false;
        boolean acceptorLoggedIn = false;
        boolean healthyEstablished = false;
        boolean metadataVerified = false;
        boolean independentArrays = false;
        boolean messageVerified = false;
        boolean postMessageMetadataVerified = false;
        int metadataQueries = 0;
        int wrappedTokenBytes = 0;
        int wrapCalls = 0;
        int unwrapCalls = 0;
        int[] snapshot = null;
        boolean cleanupReturned = true;
        String stage = "preconditions";
        String failureType = "";
        int inquiryMajor = -1;
        int inquiryMinor = -1;
        try {
            require(args.length == 0, "no consumer arguments allowed");
            require("true".equals(System.getProperty("javax.security.auth.useSubjectCredsOnly")), "Subject-only property missing");
            require("true".equals(System.getProperty("sun.security.krb5.disableReferrals")), "referral property missing");
            require("/state/fixture/krb5.conf".equals(System.getProperty("java.security.krb5.conf")), "explicit config differs");
            for (String name : new String[] {"sun.security.krb5.principal", "sun.security.jgss.native",
                    "java.security.krb5.kdc", "java.security.krb5.realm", "sun.security.krb5.rcache",
                    "java.security.auth.login.config", "sun.security.krb5.debug", "sun.security.jgss.debug",
                    "java.security.properties", "sun.security.jgss.mechanism"}) {
                require(System.getProperty(name) == null, "alternate property present");
            }
            CallbackHandler noPrompt = callbacks -> {throw new IOException("unexpected fixture callback");};
            clientLogin = new LoginContext("prisena-fixture", clientSubject, noPrompt,
                    new FixtureConfiguration(CLIENT, "/state/fixture/client.keytab", true));
            acceptorLogin = new LoginContext("prisena-fixture", acceptorSubject, noPrompt,
                    new FixtureConfiguration(ACCEPTOR, "/state/fixture/acceptor.keytab", false));
            stage = "client-login";
            clientLogin.login();
            clientLoggedIn = true;
            stage = "acceptor-login";
            acceptorLogin.login();
            acceptorLoggedIn = true;
            Oid kerberos = new Oid("1.2.840.113554.1.2.2");
            Oid principal = new Oid("1.2.840.113554.1.2.2.1");
            GSSManager manager = GSSManager.getInstance();
            stage = "explicit-credentials";
            clientCredential = as(clientSubject, () -> manager.createCredential(
                    manager.createName(CLIENT, principal, kerberos), GSSCredential.DEFAULT_LIFETIME,
                    kerberos, GSSCredential.INITIATE_ONLY));
            acceptorCredential = as(acceptorSubject, () -> manager.createCredential(
                    manager.createName(ACCEPTOR, principal, kerberos), GSSCredential.DEFAULT_LIFETIME,
                    kerberos, GSSCredential.ACCEPT_ONLY));
            GSSCredential actualClientCredential = clientCredential;
            GSSCredential actualAcceptorCredential = acceptorCredential;
            stage = "public-contexts";
            client = as(clientSubject, () -> manager.createContext(
                    manager.createName(ACCEPTOR, principal, kerberos), kerberos,
                    actualClientCredential, GSSContext.DEFAULT_LIFETIME));
            acceptor = as(acceptorSubject, () -> manager.createContext(actualAcceptorCredential));
            client.requestMutualAuth(true);
            client.requestReplayDet(true);
            client.requestSequenceDet(true);
            client.requestConf(true);
            client.requestInteg(true);
            client.requestCredDeleg(false);
            stage = "normal-handshake";
            establish(clientSubject, acceptorSubject, client, acceptor);
            healthy(client, true, kerberos);
            healthy(acceptor, false, kerberos);
            healthyEstablished = true;
            stage = "same-context-metadata";
            require(acceptor instanceof ExtendedGSSContext, "actual public wrapper lacks inquiry");
            ExtendedGSSContext actual = (ExtendedGSSContext) acceptor;
            metadataQueries++;
            int[] first = metadata(acceptorSubject, actual);
            metadataQueries++;
            int[] second = metadata(acceptorSubject, actual);
            require(first != second && Arrays.equals(first, second), "ordinary inquiries did not return fresh stable arrays");
            snapshot = Arrays.copyOf(second, second.length);
            metadataVerified = true;
            stage = "caller-array-independence";
            first[0] = 0; // Only caller-owned nonsecret metadata is mutated, never a protocol token.
            require(Arrays.equals(second, snapshot), "mutation affected the other caller result");
            metadataQueries++;
            int[] third = metadata(acceptorSubject, actual);
            require(third != first && third != second && Arrays.equals(third, snapshot)
                    && first[0] == 0, "caller mutation affected context or later inquiry");
            healthy(client, true, kerberos);
            healthy(acceptor, false, kerberos);
            independentArrays = true;
            stage = "one-confidential-public-message";
            MessageProp wrapProperties = new MessageProp(0, true);
            GSSContext sameAcceptor = acceptor;
            GSSContext sameClient = client;
            wrapCalls++;
            byte[] wrapped = as(acceptorSubject, () -> sameAcceptor.wrap(
                    PUBLIC_MESSAGE, 0, PUBLIC_MESSAGE.length, wrapProperties));
            require(wrapped != null && wrapped.length > 0 && wrapped.length <= 65_536,
                    "single normal wrapped token bound differs");
            wrappedTokenBytes = wrapped.length;
            confidentialNormalMessage(wrapProperties);
            MessageProp unwrapProperties = new MessageProp(0, false);
            unwrapCalls++;
            byte[] plain = as(clientSubject, () -> sameClient.unwrap(
                    wrapped, 0, wrapped.length, unwrapProperties));
            confidentialNormalMessage(unwrapProperties);
            require(Arrays.equals(PUBLIC_MESSAGE, plain), "one normal public-message oracle differs");
            messageVerified = true;
            stage = "post-message-same-context-metadata";
            metadataQueries++;
            int[] fourth = metadata(acceptorSubject, actual);
            require(fourth != first && fourth != second && fourth != third
                    && Arrays.equals(fourth, snapshot) && Arrays.equals(second, snapshot)
                    && Arrays.equals(third, snapshot) && first[0] == 0,
                    "metadata changed after the same-context message");
            healthy(client, true, kerberos);
            healthy(acceptor, false, kerberos);
            postMessageMetadataVerified = true;
            stage = "green-observed";
        } catch (Throwable failure) {
            failureType = failure.getClass().getName();
            Throwable status = failure instanceof java.security.PrivilegedActionException
                    ? ((java.security.PrivilegedActionException) failure).getException() : failure;
            if (status instanceof GSSException) {
                inquiryMajor = ((GSSException) status).getMajor();
                inquiryMinor = ((GSSException) status).getMinor();
            }
        } finally {
            if (client != null) try {client.dispose();} catch (Throwable failure) {cleanupReturned = false;}
            if (acceptor != null) try {acceptor.dispose();} catch (Throwable failure) {cleanupReturned = false;}
            if (clientCredential != null) try {clientCredential.dispose();} catch (Throwable failure) {cleanupReturned = false;}
            if (acceptorCredential != null) try {acceptorCredential.dispose();} catch (Throwable failure) {cleanupReturned = false;}
            if (clientLoggedIn) try {clientLogin.logout();} catch (Throwable failure) {cleanupReturned = false;}
            if (acceptorLoggedIn) try {acceptorLogin.logout();} catch (Throwable failure) {cleanupReturned = false;}
        }
        boolean passed = healthyEstablished && metadataVerified && independentArrays
                && messageVerified && postMessageMetadataVerified && cleanupReturned
                && metadataQueries == 4 && wrapCalls == 1 && unwrapCalls == 1 && failureType.isEmpty();
        System.out.println("{\"schema\":\"prisena-healthy-metadata-green-v1\",\"passed\":" + passed
                + ",\"healthyEstablished\":" + healthyEstablished + ",\"metadataVerified\":" + metadataVerified
                + ",\"independentArrays\":" + independentArrays + ",\"messageVerified\":" + messageVerified
                + ",\"postMessageMetadataVerified\":" + postMessageMetadataVerified
                + ",\"metadataQueries\":" + metadataQueries + ",\"wrapCalls\":" + wrapCalls
                + ",\"unwrapCalls\":" + unwrapCalls + ",\"wrappedTokenBytes\":" + wrappedTokenBytes
                + ",\"publicMessageBytes\":32,\"metadata\":" + (snapshot == null ? "null" : Arrays.toString(snapshot))
                + ",\"cleanupReturned\":" + cleanupReturned + ",\"stage\":\"" + stage
                + "\",\"failureType\":\"" + failureType + "\",\"gssMajor\":" + inquiryMajor
                + ",\"gssMinor\":" + inquiryMinor + ",\"processingCalls\":" + calls
                + ",\"aggregateTokenBytes\":" + tokenBytes + "}");
        if (!passed) System.exit(1);
    }
}
