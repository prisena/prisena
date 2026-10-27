package prisena.fixture;

import java.io.IOException;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.fs.Path;

/** Fixed private-stdio control for one owned, normal-only fixture process. */
final class NormalServiceControl {
  private NormalServiceControl() { }

  static Configuration configuration(String[] arguments) throws IOException {
    if (arguments.length != 0) throw new IOException("normal service accepts no arguments");
    Configuration configuration = new Configuration(false);
    configuration.addResource(new Path("/state/hdfs-conf/core-site.xml"));
    configuration.addResource(new Path("/state/hdfs-conf/hdfs-site.xml"));
    return configuration;
  }

  static void report(String marker) throws IOException {
    System.out.println(marker);
    System.out.flush();
    if (System.out.checkError()) throw new IOException("normal service control output failed");
  }

  static void awaitNormalStop() throws IOException {
    byte[] expected = {'S', 'T', 'O', 'P', '\n'};
    for (byte value : expected) {
      if (System.in.read() != value) throw new IOException("normal service control refused");
    }
    if (System.in.read() != -1) throw new IOException("normal service control trailing input refused");
  }

  static void attachCleanup(Throwable primary, Throwable cleanup) {
    if (primary != cleanup) primary.addSuppressed(cleanup);
  }
}
