package prisena.fixture;

import java.lang.ref.WeakReference;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import org.apache.log4j.Layout;
import org.apache.log4j.Level;
import org.apache.log4j.spi.LoggingEvent;

/** Frozen-fixture metadata only; supplies no transfer, credential or lifecycle authority. */
public final class TcpReadTraceLayout extends Layout {
  private static final String LOGGER =
      "org.apache.hadoop.hdfs.server.datanode.DataNode.clienttrace";
  private static final String TASK_LABEL = "prisena_tcp_reuse_v1";
  private static final String SCHEMA = "prisena-ordinary-tcp-read-trace-v1";
  private static final String REFUSAL = "{\"schema\":\"" + SCHEMA
      + "\",\"valid\":false,\"reason\":\"target-trace-refused\","
      + "\"tcpReuseQualified\":false}\n";
  private static final Pattern SEED_CLIENT = Pattern.compile(
      ", cliID: DFSClient_NONMAPREDUCE_-?(?:0|[1-9][0-9]{0,9})_[1-9][0-9]{0,18},");
  // Exact DN_CLIENTTRACE_FORMAT separators; each variable is printable bounded metadata.
  private static final Pattern TARGET = Pattern.compile(
      "^src: /?127\\.0\\.0\\.1:19966, dest: /?127\\.0\\.0\\.1:([1-9][0-9]{0,4}),"
      + " volume: , bytes: ([0-9]{1,10}), op: HDFS_READ, cliID: "
      + "(DFSClient_prisena_tcp_reuse_v1_(-?(?:0|[1-9][0-9]{0,9}))_([1-9][0-9]{0,18})),"
      + " offset: ([0-9]{1,10}), srvID: ([A-Za-z0-9_-]{1,64}),"
      + " blockid: ([A-Za-z0-9_.:-]{1,256}), duration\\(ns\\): ([0-9]{1,19})$");

  private WeakReference<Thread> firstThread;
  private int targetRows;
  private boolean refused;

  @Override
  public void activateOptions() {
    // All diagnostic policy is fixed in this exact class; no configurable getters/hooks.
  }

  @Override
  public boolean ignoresThrowable() {
    // Prevent WriterAppender from separately appending raw Throwable text.
    return false;
  }

  private String refuse() {
    if (refused) {
      return "";
    }
    refused = true;
    return REFUSAL;
  }

  private static boolean printableAscii(String value) {
    for (int index = 0; index < value.length(); index++) {
      char next = value.charAt(index);
      if (next < 32 || next > 126) {
        return false;
      }
    }
    return true;
  }

  private static long boundedLong(String value, long maximum) {
    long number = Long.parseLong(value);
    if (number < 0 || number > maximum) {
      throw new IllegalArgumentException("fixed numeric metadata bound");
    }
    return number;
  }

  @Override
  public synchronized String format(LoggingEvent event) {
    if (refused) {
      return "";
    }
    if (event == null || event.getClass() != LoggingEvent.class) {
      return refuse();
    }
    if (!LOGGER.equals(event.getLoggerName()) || event.getLevel() != Level.DEBUG) {
      return "";
    }
    Object object = event.getMessage();
    if (!(object instanceof String)) {
      return refuse();
    }
    String message = (String) object;
    if (message.length() > 2048 || !printableAscii(message)) {
      return refuse();
    }
    if (!message.contains(TASK_LABEL)) {
      if (SEED_CLIENT.matcher(message).find()
          || message.contains(", cliID: prisena-normal-public,")) {
        return "";
      }
      return refuse();
    }
    if (targetRows >= 2) {
      return refuse();
    }
    Matcher match = TARGET.matcher(message);
    if (!match.matches()) {
      return refuse();
    }
    try {
      int clientPort = (int) boundedLong(match.group(1), 65535);
      long transferBytes = boundedLong(match.group(2), 131072);
      Integer.parseInt(match.group(4)); // The public DFSClient random-int suffix.
      long clientCreatorThreadId = boundedLong(match.group(5), Long.MAX_VALUE);
      long offset = boundedLong(match.group(6), 65536);
      long durationNs = boundedLong(match.group(9), Long.MAX_VALUE);
      Thread current = Thread.currentThread();
      if (clientPort == 0 || clientCreatorThreadId == 0
          || current.getClass() != Thread.class || current.getId() <= 0) {
        return refuse();
      }
      if (targetRows == 0) {
        firstThread = new WeakReference<>(current);
      }
      boolean sameFirstThread = firstThread.get() == current;
      targetRows++;
      // Every String below was matched against an ASCII alphabet without JSON metacharacters.
      String result = "{\"schema\":\"" + SCHEMA + "\",\"valid\":true,\"targetOrdinal\":"
          + targetRows + ",\"threadId\":" + current.getId()
          + ",\"plainThread\":true,\"sameFirstThread\":" + sameFirstThread
          + ",\"serverHost\":\"127.0.0.1\",\"serverPort\":19966"
          + ",\"clientHost\":\"127.0.0.1\",\"clientPort\":" + clientPort
          + ",\"blockSenderTransferBytes\":" + transferBytes + ",\"offset\":" + offset
          + ",\"clientId\":\"" + match.group(3) + "\",\"serverId\":\"" + match.group(7)
          + "\",\"blockIdentifier\":\"" + match.group(8) + "\",\"durationNs\":" + durationNs
          + ",\"tcpReuseQualified\":false}\n";
      if (result.length() > 2048) {
        return refuse();
      }
      return result;
    } catch (RuntimeException failure) {
      return refuse();
    }
  }
}
