package org.apache.hadoop.hdfs.server.datanode;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HexFormat;

/** PREPARED acceptance-only refusal. No token, credential, file, socket or worker owner. */
final class PrisenaAcceptanceTokenRefusal {
  static final String PROPERTY = "dfs.datanode.prisena.acceptance.tn5.arm.v1";
  static final int MAX_ARM_CHARS = 2048;
  static final int MAX_CONNECTIONS = 16;
  enum Result { NO_MATCH, CONSUMED, EXPIRED }
  private enum State { ARMED, CONSUMED, EXPIRED }
  // Immutable non-secret descriptions. They do NOT authenticate Job/path authority.
  private final String runId, serverEpoch, baseBundleSha256, witnessSha256, ownedPath, pool;
  private final long fileId, blockId, generation, blockLength, offset, length, startedNanos, ttlNanos;
  private final int expectedConnection;
  private int connections;
  private boolean connectionOverflow;
  private State state = State.ARMED;

  private PrisenaAcceptanceTokenRefusal(String[] f, long now) throws IOException {
    runId = text(f[0], "[A-Za-z0-9._-]{1,80}");
    serverEpoch = text(f[1], "[0-9a-f]{32}");
    baseBundleSha256 = text(f[2], "[0-9a-f]{64}");
    witnessSha256 = text(f[3], "[0-9a-f]{64}");
    fileId = positive(f[4]);
    String target = text(f[5], "oracle[.]parquet|oracle-copy");
    pool = text(f[6], "BP-[A-Za-z0-9._-]{1,156}");
    blockId = positive(f[7]); generation = positive(f[8]); blockLength = positive(f[9]);
    offset = nonnegative(f[10]); length = positive(f[11]);
    long ttlMillis = positive(f[12]); long expected = positive(f[13]);
    if (blockLength > 411836 || offset > blockLength || length > blockLength - offset
        || ttlMillis > 60000 || expected > MAX_CONNECTIONS) throw refused();
    expectedConnection = (int) expected;
    startedNanos = now; ttlNanos = ttlMillis * 1000000L;
    try {
      byte[] digest = MessageDigest.getInstance("SHA-256").digest(runId.getBytes(StandardCharsets.US_ASCII));
      ownedPath = "/acceptance/alice/hd16-owned-" + HexFormat.of().formatHex(digest).substring(0, 24)
          + "/" + target;
    } catch (NoSuchAlgorithmException impossible) { throw new IOException("SHA-256 unavailable"); }
  }

  /** No interpolation/defaults. No arm means no slot allocation. */
  static PrisenaAcceptanceTokenRefusal fromRaw(String raw, String service, int port, long now)
      throws IOException {
    if (raw == null) return null;
    if (raw.isEmpty() || raw.length() > MAX_ARM_CHARS
        || !"dn/fixture.test@PRISENA.TEST".equals(service) || port != 19868
        || !StandardCharsets.US_ASCII.newEncoder().canEncode(raw)) throw refused();
    String[] fields = raw.split("\\|", 15);
    if (fields.length != 14) throw refused();
    return new PrisenaAcceptanceTokenRefusal(fields, now);
  }

  /** Actual authenticated + token-validated READ_BLOCK connection ordinal. Not a Job identity. */
  synchronized int registerAuthenticatedReadConnection() {
    if (state != State.ARMED) return 0;
    if (connections >= MAX_CONNECTIONS) { connectionOverflow = true; return 0; }
    return ++connections;
  }

  /** Caller must first complete actual GSS and original token checkAccess successfully. */
  synchronized Result attempt(String authenticatedPrincipal, int connection, String blockPool,
      long id, long gs, long bytes, long start, long count, long now) {
    if (state != State.ARMED) return Result.NO_MATCH;
    long elapsed = now - startedNanos; // nanoTime wrap-safe within the fixed <=60s interval.
    if (elapsed < 0 || elapsed >= ttlNanos) { state = State.EXPIRED; return Result.EXPIRED; }
    if (connectionOverflow || connection != expectedConnection
        || !"alice@PRISENA.TEST".equals(authenticatedPrincipal) || !pool.equals(blockPool)
        || id != blockId || gs != generation || bytes != blockLength
        || start != offset || count != length) return Result.NO_MATCH;
    state = State.CONSUMED;
    return Result.CONSUMED;
  }

  /** Bounded fixed metadata only. Never includes supplied identity, token or private exception text. */
  synchronized String snapshot() {
    return "state=" + state + " consumed=" + (state == State.CONSUMED ? 1 : 0)
        + " expired=" + (state == State.EXPIRED ? 1 : 0)
        + " armed=" + (state == State.ARMED ? 1 : 0) + " run=" + runId + " epoch=" + serverEpoch
        + " baseBundle=" + baseBundleSha256 + " witness=" + witnessSha256
        + " fileId=" + fileId + " ownedPath=" + ownedPath
        + " expectedAuthenticatedReadConnection=" + expectedConnection + " constructed=" + connections
        + " overflow=" + connectionOverflow;
  }

  private static String text(String value, String regex) throws IOException {
    if (!value.matches(regex)) throw refused();
    return value;
  }
  private static long nonnegative(String value) throws IOException {
    if (!value.matches("0|[1-9][0-9]{0,18}")) throw refused();
    try { return Long.parseLong(value); } catch (NumberFormatException failure) { throw refused(); }
  }
  private static long positive(String value) throws IOException {
    long n = nonnegative(value); if (n == 0) throw refused(); return n;
  }
  private static IOException refused() { return new IOException("acceptance startup arm refused"); }
}
