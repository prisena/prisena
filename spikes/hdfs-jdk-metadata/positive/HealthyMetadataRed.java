import com.sun.security.jgss.ExtendedGSSContext;
import com.sun.security.jgss.InquireType;
import java.io.IOException;
import java.security.PrivilegedExceptionAction;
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

/** One healthy genuine public-context missing-feature observation; no SASL. */
public final class HealthyMetadataRed {
    private static final String CLIENT = "metadata-client@PRISENA.METADATA.INVALID";
    private static final String ACCEPTOR = "metadata-service/fixture@PRISENA.METADATA.INVALID";
    private static final String MODULE = "com.sun.security.auth.module.Krb5LoginModule";
    private static final long HANDSHAKE_NANOS = 30_000_000_000L;
    private static int calls;
    private static int tokenBytes;
    private static long deadline;

    private HealthyMetadataRed() {}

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
        boolean featureRed = false;
        boolean inquiryReturned = false;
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
            stage = "healthy-inquiry";
            require(acceptor instanceof ExtendedGSSContext, "actual public wrapper lacks inquiry");
            ExtendedGSSContext actual = (ExtendedGSSContext) acceptor;
            try {
                as(acceptorSubject, () -> actual.inquireSecContext(
                        InquireType.PRISENA_PROTOTYPE_KRB5_CONTEXT_METADATA_V1));
                inquiryReturned = true;
                throw new IllegalStateException("metadata unexpectedly implemented before feature RED");
            } catch (java.security.PrivilegedActionException wrapped) {
                Exception original = wrapped.getException();
                if (!(original instanceof GSSException)) throw wrapped;
                GSSException gss = (GSSException) original;
                inquiryMajor = gss.getMajor();
                inquiryMinor = gss.getMinor();
                require(inquiryMajor == GSSException.UNAVAILABLE, "healthy inquiry had different status");
                featureRed = true;
            }
            stage = "feature-red-observed";
        } catch (Throwable failure) {
            failureType = failure.getClass().getName();
        } finally {
            if (client != null) try {client.dispose();} catch (Throwable failure) {cleanupReturned = false;}
            if (acceptor != null) try {acceptor.dispose();} catch (Throwable failure) {cleanupReturned = false;}
            if (clientCredential != null) try {clientCredential.dispose();} catch (Throwable failure) {cleanupReturned = false;}
            if (acceptorCredential != null) try {acceptorCredential.dispose();} catch (Throwable failure) {cleanupReturned = false;}
            if (clientLoggedIn) try {clientLogin.logout();} catch (Throwable failure) {cleanupReturned = false;}
            if (acceptorLoggedIn) try {acceptorLogin.logout();} catch (Throwable failure) {cleanupReturned = false;}
        }
        boolean passed = featureRed && healthyEstablished && cleanupReturned && failureType.isEmpty();
        System.out.println("{\"schema\":\"prisena-healthy-metadata-red-v1\",\"passed\":" + passed
                + ",\"healthyEstablished\":" + healthyEstablished + ",\"featureRed\":" + featureRed
                + ",\"inquiryReturned\":" + inquiryReturned
                + ",\"cleanupReturned\":" + cleanupReturned + ",\"stage\":\"" + stage
                + "\",\"failureType\":\"" + failureType + "\",\"inquiryMajor\":" + inquiryMajor
                + ",\"inquiryMinor\":" + inquiryMinor + ",\"processingCalls\":" + calls
                + ",\"aggregateTokenBytes\":" + tokenBytes + "}");
        if (!passed) System.exit(1);
    }
}
