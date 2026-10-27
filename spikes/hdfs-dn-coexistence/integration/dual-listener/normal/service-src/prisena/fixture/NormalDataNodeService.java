package prisena.fixture;

import java.io.IOException;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.hdfs.server.datanode.DataNode;

/** Owns one real DataNode through its public normal startup and shutdown calls. */
public final class NormalDataNodeService {
  private NormalDataNodeService() { }

  public static void main(String[] arguments) throws Throwable {
    Configuration configuration = NormalServiceControl.configuration(arguments);
    DataNode node = null;
    boolean stopAttempted = false;
    Throwable primary = null;
    try {
      node = DataNode.createDataNode(new String[0], configuration);
      if (node == null) throw new IOException("normal DataNode startup returned no owner");
      NormalServiceControl.report("PRISENA_NORMAL_DN_CREATE_RETURNED");
      NormalServiceControl.awaitNormalStop();
      stopAttempted = true;
      node.shutdown();
      NormalServiceControl.report("PRISENA_NORMAL_DN_SHUTDOWN_RETURNED");
    } catch (Throwable failure) {
      primary = failure;
      throw failure;
    } finally {
      if (node != null && !stopAttempted) {
        stopAttempted = true;
        try {
          node.shutdown();
        } catch (Throwable cleanup) {
          if (primary == null) throw cleanup;
          NormalServiceControl.attachCleanup(primary, cleanup);
        }
      }
    }
  }
}
