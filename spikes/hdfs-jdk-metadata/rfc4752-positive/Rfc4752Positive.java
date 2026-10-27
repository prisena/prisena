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

/** Finite normal RFC4752 input definition; actual outcomes are recorded separately. */
public final class Rfc4752Positive {
    private static final String CLIENT = "metadata-client@PRISENA.METADATA.INVALID";
    private static final String ACCEPTOR = "metadata-service/fixture@PRISENA.METADATA.INVALID";
    private static final String MODULE = "com.sun.security.auth.module.Krb5LoginModule";
    private static final long HANDSHAKE_NANOS = 30_000_000_000L;
    private static final byte[] PUBLIC_MESSAGE = new byte[] {
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31};
    private static final int SERVER_RECEIVE_MAX = 65_536;
    private static final int CLIENT_RECEIVE_MAX = 32_768;
    private static boolean finalClientOutputWasNull;
    private static int finalClientOutputBytes = -1;
    private static int calls;
    private static int tokenBytes;
    private static long deadline;

    private Rfc4752Positive() {}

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
        }
        return token;
    }

    private static byte[] establish(Subject clientSubject, Subject acceptorSubject,
                                  GSSContext client, GSSContext acceptor) throws Exception {
        deadline = System.nanoTime() + HANDSHAKE_NANOS;
        boolean finalServerTokenConsumed = false;
        processingCall();
        byte[] toAcceptor = returnedToken(as(clientSubject,
                () -> client.initSecContext(new byte[0], 0, 0)));
        while (true) {
            if (toAcceptor != null && toAcceptor.length > 0) {
                byte[] incoming = toAcceptor;
                processingCall();
                byte[] toClient = returnedToken(as(acceptorSubject,
                        () -> acceptor.acceptSecContext(incoming, 0, incoming.length)));
                toAcceptor = null;
                if (toClient != null && toClient.length > 0) {
                    processingCall();
                    toAcceptor = returnedToken(as(clientSubject,
                            () -> client.initSecContext(toClient, 0, toClient.length)));
                    finalServerTokenConsumed = true;
                }
            }
            if (client.isEstablished() && acceptor.isEstablished()) {
                require(finalServerTokenConsumed && (toAcceptor == null || toAcceptor.length == 0),
                        "normal final client GSS response differs");
                finalClientOutputWasNull = toAcceptor == null;
                finalClientOutputBytes = toAcceptor == null ? 0 : toAcceptor.length;
                // Ordinary SASL adapter event, not another acceptSecContext call.
                return toAcceptor == null ? new byte[0] : toAcceptor;
            }
            require(toAcceptor != null && toAcceptor.length > 0, "healthy GSS establishment stalled");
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

    private static void normalProperties(MessageProp properties, boolean privacy) {
        require(properties.getPrivacy() == privacy && properties.getQOP() == 0,
                "actual RFC4752 message privacy or QOP differs");
        require(!properties.isDuplicateToken() && !properties.isOldToken()
                && !properties.isUnseqToken() && !properties.isGapToken(),
                "normal message supplementary status differs");
    }

    private static byte[] layerBytes(int receiveMax) {
        require(receiveMax > 0 && receiveMax <= 65_536, "finite receive max differs");
        return new byte[] {4, (byte) (receiveMax >>> 16), (byte) (receiveMax >>> 8), (byte) receiveMax};
    }

    private static int receiveMax(byte[] actual) {
        require(actual != null && actual.length == 4 && actual[0] == 4,
                "normal auth-conf-only layer message differs");
        int result = ((actual[1] & 0xff) << 16) | ((actual[2] & 0xff) << 8) | (actual[3] & 0xff);
        require(result > 0 && result <= 65_536, "actual finite receive max differs");
        return result;
    }

    private static byte[] applicationRecord(byte[] token, int receiverMax) {
        require(token != null && token.length > 0 && token.length <= receiverMax
                && token.length <= 65_536, "application protected token limit differs");
        byte[] frame = new byte[4 + token.length];
        frame[0] = (byte) (token.length >>> 24);
        frame[1] = (byte) (token.length >>> 16);
        frame[2] = (byte) (token.length >>> 8);
        frame[3] = (byte) token.length;
        System.arraycopy(token, 0, frame, 4, token.length);
        return frame;
    }

    private static byte[] protectedRecordToken(byte[] frame, int receiveMax) {
        require(frame != null && frame.length >= 4 && frame.length <= 65_540,
                "normal application frame bound differs");
        long length = ((frame[0] & 0xffL) << 24) | ((frame[1] & 0xffL) << 16)
                | ((frame[2] & 0xffL) << 8) | (frame[3] & 0xffL);
        require(length > 0 && length <= receiveMax && length <= 65_536
                && length + 4 == frame.length, "normal application frame length differs");
        return Arrays.copyOfRange(frame, 4, frame.length);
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
        boolean emptySaslResponseConsumed = false;
        boolean layerNegotiated = false;
        boolean selfAuthorized = false;
        boolean metadataAfterLayerVerified = false;
        boolean messageVerified = false;
        boolean postMessageMetadataVerified = false;
        boolean controlPropertiesVerified = false;
        boolean applicationPropertiesVerified = false;
        int metadataQueries = 0;
        int offerTokenBytes = 0;
        int selectionTokenBytes = 0;
        int wrappedTokenBytes = 0;
        int applicationRecordBytes = 0;
        int clientSendPlaintextLimit = -1;
        int serverSendPlaintextLimit = -1;
        int controlWrapCalls = 0;
        int controlUnwrapCalls = 0;
        int applicationWrapCalls = 0;
        int applicationUnwrapCalls = 0;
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
            byte[] clientCompletion = establish(clientSubject, acceptorSubject, client, acceptor);
            healthy(client, true, kerberos);
            healthy(acceptor, false, kerberos);
            healthyEstablished = true;
            stage = "metadata-before-layer";
            require(acceptor instanceof ExtendedGSSContext, "actual public wrapper lacks inquiry");
            ExtendedGSSContext actual = (ExtendedGSSContext) acceptor;
            metadataQueries++;
            int[] first = metadata(acceptorSubject, actual);
            snapshot = Arrays.copyOf(first, first.length);
            metadataVerified = true;
            GSSContext sameAcceptor = acceptor;
            GSSContext sameClient = client;
            stage = "empty-sasl-response-before-offer";
            require(clientCompletion != null && clientCompletion.length == 0
                    && finalClientOutputBytes == 0 && client.isEstablished() && acceptor.isEstablished(),
                    "actual final SASL adapter response differs");
            // Consume the actual final initSecContext null/zero response at the SASL adapter.
            // Never feed this empty event back into an established GSS acceptor.
            emptySaslResponseConsumed = true;
            stage = "server-layer-offer";
            byte[] offer = layerBytes(SERVER_RECEIVE_MAX);
            require(Arrays.equals(offer, new byte[] {4, 1, 0, 0}), "selected server offer literal differs");
            require(as(acceptorSubject, () -> sameAcceptor.getWrapSizeLimit(0, false, 65_536)) >= offer.length,
                    "server integrity control plaintext limit too small");
            MessageProp offerWrapProperties = new MessageProp(0, false);
            controlWrapCalls++;
            byte[] protectedOffer = as(acceptorSubject,
                    () -> sameAcceptor.wrap(offer, 0, offer.length, offerWrapProperties));
            normalProperties(offerWrapProperties, false);
            require(protectedOffer != null && protectedOffer.length > 0 && protectedOffer.length <= 65_536,
                    "server protected offer bound differs");
            offerTokenBytes = protectedOffer.length;
            MessageProp offerUnwrapProperties = new MessageProp(0, false);
            controlUnwrapCalls++;
            byte[] actualOffer = as(clientSubject,
                    () -> sameClient.unwrap(protectedOffer, 0, protectedOffer.length, offerUnwrapProperties));
            normalProperties(offerUnwrapProperties, false);
            int serverReceiveMax = receiveMax(actualOffer);
            require(serverReceiveMax == SERVER_RECEIVE_MAX && Arrays.equals(actualOffer, new byte[] {4, 1, 0, 0}),
                    "actual server receive offer differs");
            stage = "client-layer-selection";
            byte[] selection = layerBytes(CLIENT_RECEIVE_MAX); // Exactly four bytes: absent authzid, no NUL suffix.
            require(Arrays.equals(selection, new byte[] {4, 0, (byte) 128, 0}), "selected client response literal differs");
            require(as(clientSubject, () -> sameClient.getWrapSizeLimit(0, false, 65_536)) >= selection.length,
                    "client integrity control plaintext limit too small");
            MessageProp selectionWrapProperties = new MessageProp(0, false);
            controlWrapCalls++;
            byte[] protectedSelection = as(clientSubject,
                    () -> sameClient.wrap(selection, 0, selection.length, selectionWrapProperties));
            normalProperties(selectionWrapProperties, false);
            require(protectedSelection != null && protectedSelection.length > 0 && protectedSelection.length <= 65_536,
                    "client protected selection bound differs");
            selectionTokenBytes = protectedSelection.length;
            MessageProp selectionUnwrapProperties = new MessageProp(0, false);
            controlUnwrapCalls++;
            byte[] actualSelection = as(acceptorSubject,
                    () -> sameAcceptor.unwrap(protectedSelection, 0, protectedSelection.length, selectionUnwrapProperties));
            normalProperties(selectionUnwrapProperties, false);
            int clientReceiveMax = receiveMax(actualSelection);
            require(clientReceiveMax == CLIENT_RECEIVE_MAX
                    && Arrays.equals(actualSelection, new byte[] {4, 0, (byte) 128, 0})
                    && actualSelection.length == 4, "actual client selection or absent authzid differs");
            controlPropertiesVerified = true;
            stage = "default-self-authorization";
            String actualAuthenticatedIdentity = actual.getSrcName().toString();
            require(CLIENT.equals(actualAuthenticatedIdentity), "default authorization identity differs");
            // The server authorizes only this exact actual credential identity as itself.
            selfAuthorized = true;
            layerNegotiated = emptySaslResponseConsumed && controlPropertiesVerified && selfAuthorized;
            require(layerNegotiated, "server layer success not established");
            // This in-memory SASL adapter signals that checked server success before application data.
            stage = "metadata-after-layer-success";
            metadataQueries++;
            int[] afterLayer = metadata(acceptorSubject, actual);
            require(afterLayer != first && Arrays.equals(afterLayer, snapshot), "metadata changed during layer exchange");
            healthy(client, true, kerberos);
            healthy(acceptor, false, kerberos);
            metadataAfterLayerVerified = true;
            clientSendPlaintextLimit = as(clientSubject, () -> sameClient.getWrapSizeLimit(0, true, serverReceiveMax));
            serverSendPlaintextLimit = as(acceptorSubject, () -> sameAcceptor.getWrapSizeLimit(0, true, clientReceiveMax));
            require(clientSendPlaintextLimit >= PUBLIC_MESSAGE.length && serverSendPlaintextLimit >= PUBLIC_MESSAGE.length,
                    "actual directional application plaintext limit too small");
            stage = "one-confidential-sasl-record";
            MessageProp appWrapProperties = new MessageProp(0, true);
            applicationWrapCalls++;
            byte[] wrapped = as(acceptorSubject,
                    () -> sameAcceptor.wrap(PUBLIC_MESSAGE, 0, PUBLIC_MESSAGE.length, appWrapProperties));
            normalProperties(appWrapProperties, true);
            require(wrapped != null && wrapped.length > 0 && wrapped.length <= clientReceiveMax
                    && wrapped.length <= 65_536, "server wrapped application token bound differs");
            wrappedTokenBytes = wrapped.length;
            byte[] record = applicationRecord(wrapped, clientReceiveMax);
            applicationRecordBytes = record.length;
            byte[] deliveredToken = protectedRecordToken(record, clientReceiveMax);
            MessageProp appUnwrapProperties = new MessageProp(0, false);
            applicationUnwrapCalls++;
            byte[] plain = as(clientSubject,
                    () -> sameClient.unwrap(deliveredToken, 0, deliveredToken.length, appUnwrapProperties));
            normalProperties(appUnwrapProperties, true);
            require(Arrays.equals(PUBLIC_MESSAGE, plain), "normal confidential SASL record plaintext differs");
            applicationPropertiesVerified = true;
            messageVerified = true;
            stage = "metadata-after-application";
            metadataQueries++;
            int[] afterMessage = metadata(acceptorSubject, actual);
            require(afterMessage != first && afterMessage != afterLayer && Arrays.equals(afterMessage, snapshot),
                    "metadata changed after same-context SASL record");
            healthy(client, true, kerberos);
            healthy(acceptor, false, kerberos);
            postMessageMetadataVerified = true;
            stage = "rfc4752-positive-observed";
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
        boolean passed = healthyEstablished && metadataVerified && emptySaslResponseConsumed
                && layerNegotiated && selfAuthorized && controlPropertiesVerified && metadataAfterLayerVerified
                && messageVerified && applicationPropertiesVerified && postMessageMetadataVerified && cleanupReturned
                && metadataQueries == 3 && controlWrapCalls == 2 && controlUnwrapCalls == 2
                && applicationWrapCalls == 1 && applicationUnwrapCalls == 1 && failureType.isEmpty();
        System.out.println("{\"schema\":\"prisena-rfc4752-normal-positive-v1\",\"passed\":" + passed
                + ",\"healthyEstablished\":" + healthyEstablished + ",\"metadataVerified\":" + metadataVerified
                + ",\"emptySaslResponseConsumed\":" + emptySaslResponseConsumed
                + ",\"finalClientOutputWasNull\":" + finalClientOutputWasNull
                + ",\"finalClientOutputBytes\":" + finalClientOutputBytes
                + ",\"layerNegotiated\":" + layerNegotiated + ",\"selfAuthorized\":" + selfAuthorized
                + ",\"controlPropertiesVerified\":" + controlPropertiesVerified
                + ",\"metadataAfterLayerVerified\":" + metadataAfterLayerVerified
                + ",\"messageVerified\":" + messageVerified
                + ",\"applicationPropertiesVerified\":" + applicationPropertiesVerified
                + ",\"postMessageMetadataVerified\":" + postMessageMetadataVerified
                + ",\"metadataQueries\":" + metadataQueries + ",\"controlWrapCalls\":" + controlWrapCalls
                + ",\"controlUnwrapCalls\":" + controlUnwrapCalls
                + ",\"applicationWrapCalls\":" + applicationWrapCalls
                + ",\"applicationUnwrapCalls\":" + applicationUnwrapCalls
                + ",\"offerTokenBytes\":" + offerTokenBytes + ",\"selectionTokenBytes\":" + selectionTokenBytes
                + ",\"wrappedTokenBytes\":" + wrappedTokenBytes + ",\"applicationRecordBytes\":" + applicationRecordBytes
                + ",\"serverReceiveMax\":65536,\"clientReceiveMax\":32768"
                + ",\"clientSendPlaintextLimit\":" + clientSendPlaintextLimit
                + ",\"serverSendPlaintextLimit\":" + serverSendPlaintextLimit
                + ",\"publicMessageBytes\":32,\"metadata\":" + (snapshot == null ? "null" : Arrays.toString(snapshot))
                + ",\"cleanupReturned\":" + cleanupReturned + ",\"stage\":\"" + stage
                + "\",\"failureType\":\"" + failureType + "\",\"gssMajor\":" + inquiryMajor
                + ",\"gssMinor\":" + inquiryMinor + ",\"processingCalls\":" + calls
                + ",\"aggregateTokenBytes\":" + tokenBytes + "}");
        if (!passed) System.exit(1);
    }
}
