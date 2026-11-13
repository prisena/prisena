package org.apache.hadoop.hdfs.server.datanode;

import java.io.IOException;

/** Pure metadata/state tests only. No GSS context, token, credential, server or network. */
public final class PrisenaAcceptanceTokenRefusalChecks {
  private PrisenaAcceptanceTokenRefusalChecks() { }
  private static final String SERVICE = "dn/fixture.test@PRISENA.TEST";
  private static String arm() {
    return "owned-run|" + "a".repeat(32) + "|" + "b".repeat(64) + "|" + "c".repeat(64)
        + "|7|oracle.parquet|BP-fixture|11|13|346300|346292|8|60000|1";
  }
  private static PrisenaAcceptanceTokenRefusal slot() throws IOException {
    return PrisenaAcceptanceTokenRefusal.fromRaw(arm(), SERVICE, 19868, 1000);
  }
  private static void require(boolean condition) {
    if (!condition) throw new AssertionError("pure acceptance metadata assertion");
  }
  private static void refuses(String raw, String service, int port) {
    try {
      PrisenaAcceptanceTokenRefusal.fromRaw(raw, service, port, 1000);
      throw new AssertionError("invalid metadata admitted");
    } catch (IOException expected) { /* fixed refusal, no supplied text exported */ }
  }
  private static PrisenaAcceptanceTokenRefusal.Result attempt(
      PrisenaAcceptanceTokenRefusal slot, String who, int connection, long start, long now) {
    return slot.attempt(who, connection, "BP-fixture", 11, 13, 346300, start, 8, now);
  }
  public static void main(String[] arguments) throws IOException {
    require(arguments.length == 0);
    require(PrisenaAcceptanceTokenRefusal.fromRaw(null, SERVICE, 19868, 1000) == null);
    refuses("", SERVICE, 19868);
    refuses("false", SERVICE, 19868);
    refuses(arm() + "|extra", SERVICE, 19868);
    refuses(arm(), "dn/other.test@PRISENA.TEST", 19868);
    refuses(arm(), SERVICE, 19866);
    refuses(arm().replace("oracle.parquet", "../bob"), SERVICE, 19868);
    refuses(arm().replace("60000|1", "60001|1"), SERVICE, 19868);
    refuses(arm().replace("60000|1", "60000|17"), SERVICE, 19868);
    refuses(arm().replace("346292|8", "346293|8"), SERVICE, 19868);
    refuses(arm().replace("|11|13|", "|0|13|"), SERVICE, 19868);
    refuses(arm().replace("owned-run", "é"), SERVICE, 19868);
    refuses("x".repeat(2049), SERVICE, 19868);
    PrisenaAcceptanceTokenRefusal s = slot();
    require(s.registerAuthenticatedReadConnection() == 1);
    require(attempt(s, "bob@PRISENA.TEST", 1, 346292, 1001)
        == PrisenaAcceptanceTokenRefusal.Result.NO_MATCH);
    require(attempt(s, "alice@PRISENA.TEST", 2, 346292, 1001)
        == PrisenaAcceptanceTokenRefusal.Result.NO_MATCH);
    require(attempt(s, "alice@PRISENA.TEST", 1, 346291, 1001)
        == PrisenaAcceptanceTokenRefusal.Result.NO_MATCH);
    require(s.attempt("alice@PRISENA.TEST", 1, "BP-other", 11, 13, 346300, 346292, 8, 1001)
        == PrisenaAcceptanceTokenRefusal.Result.NO_MATCH);
    require(attempt(s, "alice@PRISENA.TEST", 1, 346292, 1001)
        == PrisenaAcceptanceTokenRefusal.Result.CONSUMED);
    require(attempt(s, "alice@PRISENA.TEST", 1, 346292, 1002)
        == PrisenaAcceptanceTokenRefusal.Result.NO_MATCH);
    require(s.snapshot().contains("state=CONSUMED consumed=1 expired=0 armed=0"));
    PrisenaAcceptanceTokenRefusal expired = slot();
    require(attempt(expired, "alice@PRISENA.TEST", 1, 346292, 60000001000L)
        == PrisenaAcceptanceTokenRefusal.Result.EXPIRED);
    require(attempt(expired, "alice@PRISENA.TEST", 1, 346292, 1001)
        == PrisenaAcceptanceTokenRefusal.Result.NO_MATCH);
    require(expired.snapshot().contains("state=EXPIRED consumed=0 expired=1 armed=0"));
    PrisenaAcceptanceTokenRefusal negativeTime = slot();
    require(attempt(negativeTime, "alice@PRISENA.TEST", 1, 346292, 999)
        == PrisenaAcceptanceTokenRefusal.Result.EXPIRED);
    PrisenaAcceptanceTokenRefusal overflow = slot();
    for (int n = 1; n <= 16; n++) require(overflow.registerAuthenticatedReadConnection() == n);
    require(overflow.registerAuthenticatedReadConnection() == 0);
    require(overflow.registerAuthenticatedReadConnection() == 0);
    require(attempt(overflow, "alice@PRISENA.TEST", 1, 346292, 1001)
        == PrisenaAcceptanceTokenRefusal.Result.NO_MATCH);
    System.out.println("PURE_METADATA_ONLY: no native/GSS/server claim");
  }
}
