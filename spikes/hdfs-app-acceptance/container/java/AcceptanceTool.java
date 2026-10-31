package prisena.acceptance;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.security.MessageDigest;
import java.security.PrivilegedExceptionAction;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Deque;
import java.util.HashMap;
import java.util.HexFormat;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.fs.FSDataInputStream;
import org.apache.hadoop.fs.FSDataOutputStream;
import org.apache.hadoop.fs.FileSystem;
import org.apache.hadoop.fs.Path;
import org.apache.hadoop.fs.permission.FsPermission;
import org.apache.hadoop.hdfs.DFSClient;
import org.apache.hadoop.hdfs.DistributedFileSystem;
import org.apache.hadoop.hdfs.HdfsConfiguration;
import org.apache.hadoop.hdfs.protocol.DatanodeInfo;
import org.apache.hadoop.hdfs.protocol.DirectoryListing;
import org.apache.hadoop.hdfs.protocol.HdfsConstants;
import org.apache.hadoop.hdfs.protocol.HdfsFileStatus;
import org.apache.hadoop.hdfs.protocol.HdfsLocatedFileStatus;
import org.apache.hadoop.hdfs.protocol.LocatedBlock;
import org.apache.hadoop.hdfs.protocol.LocatedBlocks;
import org.apache.hadoop.security.UserGroupInformation;

/**
 * Fixture-only seeding, transition and observation helper for the HD-8 acceptance
 * fixture. It runs inside the fixture container with fixture keytabs only; it is
 * never part of the application and prints names, counts and timestamps only.
 *
 * <p>Usage: {@code AcceptanceTool <principal> <keytab> <command> [arguments]}.
 */
public final class AcceptanceTool {
  private static final PrintStream OUT =
      new PrintStream(new FileOutputStream(FileDescriptor.out), true, StandardCharsets.UTF_8);

  private final Configuration conf;
  private final Map<String, UserGroupInformation> logins = new HashMap<>();
  private UserGroupInformation current;

  private AcceptanceTool(Configuration conf) {
    this.conf = conf;
  }

  public static void main(String[] arguments) throws Exception {
    if (arguments.length < 3) {
      throw new IllegalArgumentException("usage: <principal> <keytab> <command> [arguments]");
    }
    FileSystem.enableSymlinks();
    Configuration conf = new HdfsConfiguration();
    UserGroupInformation.setConfiguration(conf);
    AcceptanceTool tool = new AcceptanceTool(conf);
    tool.login(arguments[0], arguments[1]);
    tool.run(arguments[2], Arrays.copyOfRange(arguments, 3, arguments.length));
    OUT.flush();
  }

  private void login(String principal, String keytab) throws IOException {
    UserGroupInformation ugi = logins.get(principal);
    if (ugi == null) {
      ugi = UserGroupInformation.loginUserFromKeytabAndReturnUGI(principal, keytab);
      logins.put(principal, ugi);
    }
    current = ugi;
  }

  private <T> T as(PrivilegedExceptionAction<T> action) throws IOException, InterruptedException {
    return current.doAs(action);
  }

  private DistributedFileSystem fs() throws IOException, InterruptedException {
    return as(() -> (DistributedFileSystem) FileSystem.get(conf));
  }

  private DFSClient client() throws IOException, InterruptedException {
    return fs().getClient();
  }

  private void run(String command, String[] a) throws Exception {
    switch (command) {
      case "ops":
        ops(a[0]);
        break;
      case "stat":
        stat(a[0]);
        break;
      case "walk":
        walk(a[0]);
        break;
      case "batches":
        batches(a[0]);
        break;
      case "sha256":
        sha256(a[0]);
        break;
      case "open":
        open(a[0]);
        break;
      case "locations":
        locations(a[0]);
        break;
      case "datanodes":
        datanodes();
        break;
      case "probe":
        probe(a[0], a[1], Long.parseLong(a[2]));
        break;
      case "wait-ready":
        waitReady(Integer.parseInt(a[0]));
        break;
      default:
        throw new IllegalArgumentException("unknown command " + command);
    }
  }

  private static FsPermission mode(String octal) {
    return new FsPermission(Short.parseShort(octal, 8));
  }

  private void ops(String file) throws Exception {
    List<String> lines = Files.readAllLines(Paths.get(file), StandardCharsets.UTF_8);
    for (String line : lines) {
      if (line.isEmpty()) {
        continue;
      }
      String[] p = line.split("\t", -1);
      DistributedFileSystem fs = fs();
      switch (p[0]) {
        case "login":
          login(p[1], p[2]);
          break;
        case "mkdir":
          as(() -> {
            Path path = new Path(p[1]);
            if (!fs().mkdirs(path, mode(p[2]))) {
              throw new IOException("mkdirs returned false");
            }
            fs().setPermission(path, mode(p[2]));
            return null;
          });
          break;
        case "chown":
          as(() -> {
            fs.setOwner(new Path(p[1]), p[2], p[3]);
            return null;
          });
          break;
        case "chmod":
          as(() -> {
            fs.setPermission(new Path(p[1]), mode(p[2]));
            return null;
          });
          break;
        case "touch":
          as(() -> {
            Path path = new Path(p[1]);
            fs.create(path, false).close();
            fs.setPermission(path, mode(p[2]));
            return null;
          });
          break;
        case "put":
          as(() -> {
            byte[] data = Files.readAllBytes(Paths.get(p[1]));
            Path path = new Path(p[2]);
            try (FSDataOutputStream out = fs.create(path, false)) {
              out.write(data);
            }
            fs.setPermission(path, mode(p[3]));
            return null;
          });
          break;
        case "bulk-touch":
          bulkTouch(fs, p[1], p[2], Integer.parseInt(p[3]), Integer.parseInt(p[4]),
              Integer.parseInt(p[5]));
          break;
        case "symlink":
          as(() -> {
            fs.createSymlink(new Path(p[1]), new Path(p[2]), false);
            return null;
          });
          break;
        case "delete":
          as(() -> {
            Path path = new Path(p[1]);
            if (fs.exists(path) && !fs.delete(path, true)) {
              throw new IOException("delete returned false");
            }
            return null;
          });
          break;
        default:
          throw new IllegalArgumentException("unknown operation " + p[0]);
      }
      OUT.println("ok\t" + p[0] + "\t" + (p.length > 1 ? p[1] : ""));
    }
  }

  private void bulkTouch(DistributedFileSystem fs, String dir, String prefix, int width, int count,
      int threads) throws Exception {
    ExecutorService pool = Executors.newFixedThreadPool(threads);
    try {
      List<Future<Void>> futures = new ArrayList<>();
      String format = "%0" + width + "d";
      for (int index = 1; index <= count; index++) {
        Path path = new Path(dir, prefix + String.format(Locale.ROOT, format, index));
        Callable<Void> task = () -> as(() -> {
          fs.create(path, false).close();
          return null;
        });
        futures.add(pool.submit(task));
      }
      for (Future<Void> future : futures) {
        future.get();
      }
    } finally {
      pool.shutdown();
      if (!pool.awaitTermination(60, TimeUnit.SECONDS)) {
        throw new IOException("bulk creation pool did not terminate");
      }
    }
  }

  private static String type(HdfsFileStatus status) {
    if (status.isSymlink()) {
      return "symlink";
    }
    return status.isDirectory() ? "dir" : "file";
  }

  private static String row(String path, HdfsFileStatus s) {
    String link = s.isSymlink() ? new String(s.getSymlinkInBytes(), StandardCharsets.UTF_8) : "";
    return String.join("\t", path, type(s), Long.toString(s.getFileId()), Long.toString(s.getLen()),
        Long.toString(s.getModificationTime()), Long.toString(s.getAccessTime()), s.getOwner(),
        s.getGroup(), String.format(Locale.ROOT, "%04o", s.getPermission().toShort()), link);
  }

  /** One getFileLinkInfo per listed path; the final component is never followed. */
  private void stat(String file) throws Exception {
    DFSClient client = client();
    for (String path : Files.readAllLines(Paths.get(file), StandardCharsets.UTF_8)) {
      if (path.isEmpty()) {
        continue;
      }
      HdfsFileStatus status = as(() -> client.getFileLinkInfo(path));
      OUT.println(status == null ? "stat\t" + path + "\tmissing" : "stat\t" + row(path, status));
    }
  }

  /** Complete recursive walk without following symlinks; prints every entry once. */
  private void walk(String root) throws Exception {
    DFSClient client = client();
    Deque<String> pending = new ArrayDeque<>();
    pending.add(root);
    while (!pending.isEmpty()) {
      String dir = pending.removeFirst();
      byte[] after = HdfsFileStatus.EMPTY_NAME;
      while (true) {
        byte[] start = after;
        DirectoryListing listing = as(() -> client.listPaths(dir, start, false));
        if (listing == null) {
          throw new IOException("directory disappeared during walk");
        }
        for (HdfsFileStatus status : listing.getPartialListing()) {
          String child = (dir.endsWith("/") ? dir : dir + "/") + status.getLocalName();
          OUT.println("walk\t" + row(child, status));
          if (status.isDirectory()) {
            pending.add(child);
          }
        }
        if (!listing.hasMore()) {
          break;
        }
        after = listing.getLastName();
      }
    }
  }

  /** Every NameNode getListing batch exactly as returned, to check batch boundaries. */
  private void batches(String dir) throws Exception {
    DFSClient client = client();
    byte[] after = HdfsFileStatus.EMPTY_NAME;
    int batch = 0;
    while (true) {
      byte[] start = after;
      DirectoryListing listing = as(() -> client.listPaths(dir, start, false));
      HdfsFileStatus[] partial = listing.getPartialListing();
      OUT.println("batch\t" + batch + "\t" + partial.length + "\t" + listing.getRemainingEntries());
      for (HdfsFileStatus status : partial) {
        OUT.println("entry\t" + batch + "\t" + status.getLocalName() + "\t" + type(status) + "\t"
            + HexFormat.of().formatHex(status.getLocalNameInBytes()));
      }
      batch++;
      if (!listing.hasMore()) {
        break;
      }
      after = listing.getLastName();
    }
  }

  /** Reads the whole file through the DataNode; prints only its length and SHA-256. */
  private void sha256(String path) throws Exception {
    DistributedFileSystem fs = fs();
    String[] result = as(() -> {
      MessageDigest digest = MessageDigest.getInstance("SHA-256");
      long total = 0;
      byte[] buffer = new byte[65536];
      try (FSDataInputStream in = fs.open(new Path(path))) {
        int read;
        while ((read = in.read(buffer)) > 0) {
          digest.update(buffer, 0, read);
          total += read;
        }
      }
      return new String[] {Long.toString(total), HexFormat.of().formatHex(digest.digest())};
    });
    OUT.println("sha256\t" + path + "\t" + result[0] + "\t" + result[1]);
  }

  /** NameNode open (getBlockLocations) only; no DataNode byte is requested. */
  private void open(String path) throws Exception {
    DistributedFileSystem fs = fs();
    as(() -> {
      InputStream in = fs.open(new Path(path));
      in.close();
      return null;
    });
    OUT.println("opened\t" + path);
  }

  /** Block offsets, sizes and NameNode-advertised replica endpoints; no token bytes. */
  private void locations(String path) throws Exception {
    DFSClient client = client();
    LocatedBlocks blocks = as(() -> client.getLocatedBlocks(path, 0, Long.MAX_VALUE));
    OUT.println("file\t" + path + "\t" + blocks.getFileLength() + "\t" + blocks.locatedBlockCount());
    for (LocatedBlock block : blocks.getLocatedBlocks()) {
      StringBuilder replicas = new StringBuilder();
      for (DatanodeInfo node : block.getLocations()) {
        if (replicas.length() > 0) {
          replicas.append(',');
        }
        replicas.append(node.getIpAddr()).append(':').append(node.getXferPort()).append('/')
            .append(node.getHostName());
      }
      OUT.println("block\t" + block.getStartOffset() + "\t" + block.getBlockSize() + "\t" + replicas);
    }
  }

  private void datanodes() throws Exception {
    DistributedFileSystem fs = fs();
    DatanodeInfo[] nodes = as(() -> fs.getDataNodeStats(HdfsConstants.DatanodeReportType.LIVE));
    for (DatanodeInfo node : nodes) {
      OUT.println("datanode\t" + node.getIpAddr() + "\t" + node.getXferPort() + "\t"
          + node.getHostName() + "\t" + node.getIpcPort() + "\t" + node.getInfoSecurePort());
    }
  }

  private static void step(String name, long before) {
    OUT.println("step\t" + name + "\t" + before + "\t" + System.currentTimeMillis());
  }

  /**
   * Calibration sequence for the observation scripts: each NameNode call is
   * separated by a pause so that audit and RPC log lines can be attributed.
   */
  private void probe(String file, String dir, long pauseMillis) throws Exception {
    DFSClient client = client();
    Thread.sleep(pauseMillis);
    long before = System.currentTimeMillis();
    as(() -> client.getFileInfo(file));
    step("getFileInfo", before);
    Thread.sleep(pauseMillis);
    before = System.currentTimeMillis();
    as(() -> client.listPaths(dir, HdfsFileStatus.EMPTY_NAME, false));
    step("getListing", before);
    Thread.sleep(pauseMillis);
    before = System.currentTimeMillis();
    HdfsLocatedFileStatus located = as(() -> client.getLocatedFileInfo(file, false));
    step("getLocatedFileInfo-noToken", before);
    OUT.println("locatedBlocks\t" + (located.getLocatedBlocks() == null ? -1
        : located.getLocatedBlocks().locatedBlockCount()));
    Thread.sleep(pauseMillis);
    before = System.currentTimeMillis();
    open(file);
    step("open-getBlockLocations", before);
  }

  private void waitReady(int seconds) throws Exception {
    long deadline = System.currentTimeMillis() + seconds * 1000L;
    IOException last = null;
    while (System.currentTimeMillis() < deadline) {
      try {
        DistributedFileSystem fs = fs();
        boolean safe = as(() -> fs.isInSafeMode());
        int live = as(() -> fs.getDataNodeStats(HdfsConstants.DatanodeReportType.LIVE)).length;
        if (!safe && live >= 1) {
          OUT.println("ready\t" + live);
          return;
        }
      } catch (IOException failure) {
        last = failure;
      }
      Thread.sleep(500);
    }
    throw new IOException("NameNode/DataNode readiness deadline", last);
  }
}
