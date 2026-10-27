package prisena.fixture;

import java.io.IOException;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.hdfs.server.namenode.NameNode;

/** Owns one real NameNode through its public normal start, stop and join calls. */
public final class NormalNameNodeService {
  private NormalNameNodeService() { }

  public static void main(String[] arguments) throws Throwable {
    Configuration configuration = NormalServiceControl.configuration(arguments);
    NameNode node = null;
    boolean stopAttempted = false;
    Throwable primary = null;
    try {
      node = NameNode.createNameNode(new String[0], configuration);
      if (node == null) throw new IOException("normal NameNode startup returned no owner");
      NormalServiceControl.report("PRISENA_NORMAL_NN_CREATE_RETURNED");
      NormalServiceControl.awaitNormalStop();
      stopAttempted = true;
      node.stop();
      node.join();
      NormalServiceControl.report("PRISENA_NORMAL_NN_STOP_JOIN_RETURNED");
    } catch (Throwable failure) {
      primary = failure;
      throw failure;
    } finally {
      if (node != null && !stopAttempted) {
        stopAttempted = true;
        try {
          node.stop();
          node.join();
        } catch (Throwable cleanup) {
          if (primary == null) throw cleanup;
          NormalServiceControl.attachCleanup(primary, cleanup);
        }
      }
    }
  }
}
