package prisena.acceptance;

import org.apache.hadoop.fs.FileSystem;
import org.apache.hadoop.hdfs.server.namenode.NameNode;

/**
 * Fixture-only NameNode entry point.
 *
 * <p>Hadoop 3.5.0 refuses symlink creation unless the NameNode JVM has called
 * {@link FileSystem#enableSymlinks()}. The acceptance namespace needs one symlink
 * so that the application's refusal to follow symlinks can be observed. Everything
 * else is the stock {@link NameNode#main} start, join and exit path.
 */
public final class AcceptanceNameNode {
  private AcceptanceNameNode() { }

  public static void main(String[] arguments) throws Exception {
    FileSystem.enableSymlinks();
    NameNode.main(arguments);
  }
}
