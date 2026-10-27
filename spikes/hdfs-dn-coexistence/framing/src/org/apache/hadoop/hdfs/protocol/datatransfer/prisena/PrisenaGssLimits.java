package org.apache.hadoop.hdfs.protocol.datatransfer.prisena;

/** Immutable local startup limits for the excluded first byte/protobuf cohort. */
public final class PrisenaGssLimits {
  private final int controlBytes;
  private final int aggregateBytes;
  private final int evaluations;
  private final int deadlineMillis;
  private final int encodedBytes;
  private final int decodedBytes;
  private final int messageBytes;
  private final int tags;
  private final int depth;

  public PrisenaGssLimits(long controlBytes, long aggregateBytes, long evaluations,
      long deadlineMillis, long encodedBytes, long decodedBytes, long messageBytes,
      long tags, long depth) {
    this.controlBytes = bounded(controlBytes, 65536);
    this.aggregateBytes = bounded(aggregateBytes, 262144);
    this.evaluations = bounded(evaluations, 8);
    this.deadlineMillis = bounded(deadlineMillis, 10000);
    this.encodedBytes = bounded(encodedBytes, 65536);
    this.decodedBytes = bounded(decodedBytes, 65536);
    this.messageBytes = bounded(messageBytes, 65536);
    this.tags = bounded(tags, 4096);
    this.depth = bounded(depth, 16);
  }

  private static int bounded(long value, int ceiling) {
    if (value <= 0 || value > ceiling) throw new IllegalArgumentException("GSS framing limit outside first cohort");
    return (int)value;
  }

  public static PrisenaGssLimits firstCohort() {
    return new PrisenaGssLimits(65536,262144,8,10000,65536,65536,65536,4096,16);
  }
  public int controlBytes() { return controlBytes; }
  public int aggregateBytes() { return aggregateBytes; }
  public int evaluations() { return evaluations; }
  public int deadlineMillis() { return deadlineMillis; }
  public int encodedBytes() { return encodedBytes; }
  public int decodedBytes() { return decodedBytes; }
  public int messageBytes() { return messageBytes; }
  public int tags() { return tags; }
  public int depth() { return depth; }
}
