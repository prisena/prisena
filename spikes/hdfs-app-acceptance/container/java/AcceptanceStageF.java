package prisena.acceptance;

import java.nio.file.Files;
import java.nio.file.Paths;
import java.security.MessageDigest;
import java.util.HexFormat;
import org.apache.hadoop.fs.FSDataInputStream;
import org.apache.hadoop.fs.FSDataOutputStream;
import org.apache.hadoop.fs.Path;
import org.apache.hadoop.fs.permission.FsPermission;
import org.apache.hadoop.hdfs.DistributedFileSystem;
import org.apache.hadoop.hdfs.HdfsConfiguration;
import org.apache.hadoop.hdfs.protocol.HdfsLocatedFileStatus;
import org.apache.hadoop.hdfs.protocol.LocatedBlock;
import org.apache.hadoop.hdfs.protocol.LocatedBlocks;
import org.apache.hadoop.security.UserGroupInformation;

/** Local-owned fixture operations only; never loaded into a service or application. */
public final class AcceptanceStageF {
  private static final int LENGTH = 346300;
  private static final String SHA =
      "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588";

  public static void main(String[] a) throws Exception {
    if (a.length < 4 || !a[1].matches("/acceptance/alice/hd16-owned-[0-9a-f]{24}")
        || !(a[2].equals("oracle.parquet") || a[2].equals("oracle-copy"))) {
      throw new IllegalArgumentException("owned HD16 path required");
    }
    String command = a[0];
    Path root = new Path(a[1]);
    Path target = new Path(root, a[2]);
    Path marker = new Path(root, ".hd16-owner");
    Path tail = new Path(root, "concat-tail");
    String owner = a[3];
    if (!owner.matches("[A-Za-z0-9._-]{1,80}")) {
      throw new IllegalArgumentException("fixture run identity required");
    }
    String suffix = HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256")
        .digest(owner.getBytes(java.nio.charset.StandardCharsets.UTF_8))).substring(0, 24);
    if (!a[1].equals("/acceptance/alice/hd16-owned-" + suffix)) {
      throw new IllegalArgumentException("root does not bind fixture run");
    }
    HdfsConfiguration conf = new HdfsConfiguration();
    UserGroupInformation.setConfiguration(conf);
    UserGroupInformation ugi = UserGroupInformation.loginUserFromKeytabAndReturnUGI(
        "alice@PRISENA.TEST", "/state/keytabs/alice.keytab");
    ugi.doAs((java.security.PrivilegedExceptionAction<Void>) () -> {
      try (DistributedFileSystem fs = (DistributedFileSystem)
          org.apache.hadoop.fs.FileSystem.newInstance(conf)) {
        byte[] baseline = Files.readAllBytes(Paths.get("/input/oracle.parquet"));
        if (baseline.length != LENGTH || !HexFormat.of().formatHex(
            MessageDigest.getInstance("SHA-256").digest(baseline)).equals(SHA)) {
          throw new IllegalStateException("oracle source differs");
        }
        if (fs.getFileLinkStatus(new Path("/acceptance/alice")).isSymlink()
            || !fs.getFileLinkStatus(new Path("/acceptance/alice")).isDirectory()) {
          throw new IllegalStateException("fixture parent changed");
        }
        if (command.equals("prepare")) {
          if (fs.exists(root)) {
            throw new IllegalStateException("owned root already exists; never adopt it");
          }
          fs.mkdirs(root, new FsPermission((short) 0700));
          put(fs, marker, owner.getBytes(java.nio.charset.StandardCharsets.UTF_8), false);
          put(fs, target, baseline, false);
          fs.setPermission(target, new FsPermission((short) 0644));
        } else {
          if (!fs.getFileLinkStatus(root).isDirectory() || fs.getFileLinkStatus(root).isSymlink()
              || !fs.getFileStatus(root).getOwner().equals("alice")
              || fs.getFileStatus(root).getPermission().toShort() != 0700
              || fs.getFileLinkStatus(marker).isSymlink()
              || !fs.getFileLinkStatus(marker).isFile()
              || !fs.getFileStatus(marker).getOwner().equals("alice")
              || fs.getFileStatus(marker).getLen() != owner.length()) {
            throw new IllegalStateException("owned root/marker mismatch");
          }
          byte[] actual = new byte[owner.length()];
          try (FSDataInputStream in = fs.open(marker)) {
            in.readFully(actual);
          }
          if (!java.util.Arrays.equals(actual, owner.getBytes(
              java.nio.charset.StandardCharsets.UTF_8))) {
            throw new IllegalStateException("owned marker mismatch");
          }
          for (org.apache.hadoop.fs.FileStatus child : fs.listStatus(root)) {
            String name = child.getPath().getName();
            if (!(name.equals(a[2]) || name.equals(".hd16-owner") || name.equals("concat-tail"))
                || child.isSymlink() || !child.isFile() || !child.getOwner().equals("alice")) {
              throw new IllegalStateException("unexpected owned root entry");
            }
          }
          switch (command) {
            case "append":
              try (FSDataOutputStream out = fs.append(target)) {
                out.write(baseline, 0, 4096);
              }
              break;
            case "truncate-regrow":
              if (!fs.truncate(target, 262144)) {
                long deadline = System.nanoTime() + java.util.concurrent.TimeUnit.SECONDS.toNanos(30);
                while (!fs.isFileClosed(target) && System.nanoTime() < deadline) {
                  Thread.sleep(100);
                }
                if (!fs.isFileClosed(target)) {
                  throw new IllegalStateException("truncate recovery deadline");
                }
              }
              try (FSDataOutputStream out = fs.append(target)) {
                out.write(baseline, 262144, baseline.length - 262144);
              }
              break;
            case "overwrite":
              baseline[0] ^= 1;
              put(fs, target, baseline, true);
              break;
            case "recreate-aba":
              long mtime = fs.getFileStatus(target).getModificationTime();
              long atime = fs.getFileStatus(target).getAccessTime();
              if (!fs.delete(target, false)) {
                throw new IllegalStateException("delete returned false");
              }
              put(fs, target, baseline, false);
              fs.setTimes(target, mtime, atime);
              break;
            case "concat":
              put(fs, tail, java.util.Arrays.copyOf(baseline, 65536), false);
              fs.concat(target, new Path[] {tail});
              break;
            case "restore":
              // No recursive delete, including after partial mutations.
              if (fs.exists(tail) && !fs.delete(tail, false)) {
                throw new IllegalStateException("tail delete returned false");
              }
              restoreContents(fs, target, baseline);
              fs.setPermission(target, new FsPermission(Short.parseShort(a[4], 8)));
              if (!fs.getFileStatus(target).getOwner().equals(a[5])
                  || !fs.getFileStatus(target).getGroup().equals(a[6])) {
                fs.setOwner(target, a[5], a[6]);
              }
              fs.setReplication(target, Short.parseShort(a[7]));
              fs.setTimes(target, Long.parseLong(a[8]), Long.parseLong(a[9]));
              break;
            case "witness":
              break;
            default:
              throw new IllegalArgumentException("unknown owned operation");
          }
        }
        witness(fs, target, command.equals("restore") ? Long.parseLong(a[9]) : null);
      }
      return null;
    });
  }

  private static void put(DistributedFileSystem fs, Path path, byte[] data, boolean overwrite)
      throws Exception {
    try (FSDataOutputStream out = fs.create(path, new FsPermission((short) 0644), overwrite,
        65536, (short) 1, 65536, null)) {
      out.write(data);
    }
  }

  private static void restoreContents(DistributedFileSystem fs, Path path, byte[] baseline)
      throws Exception {
    boolean prefixEqual = fs.exists(path) && fs.getFileStatus(path).getLen() >= LENGTH;
    if (prefixEqual) {
      byte[] prefix = new byte[LENGTH];
      try (FSDataInputStream in = fs.open(path)) {
        in.readFully(prefix);
      }
      prefixEqual = java.util.Arrays.equals(prefix, baseline);
    }
    if (prefixEqual) {
      if (fs.getFileStatus(path).getLen() > LENGTH && !fs.truncate(path, LENGTH)) {
        long deadline = System.nanoTime() + java.util.concurrent.TimeUnit.SECONDS.toNanos(30);
        while (!fs.isFileClosed(path) && System.nanoTime() < deadline) {
          Thread.sleep(100);
        }
        if (!fs.isFileClosed(path)) {
          throw new IllegalStateException("restore truncate recovery deadline");
        }
      }
    } else {
      put(fs, path, baseline, true);
    }
  }

  private static void witness(DistributedFileSystem fs, Path target, Long restoreAtime)
      throws Exception {
    // This is an INTERNAL fixture hash read; never evidence of an application range read.
    MessageDigest digest = MessageDigest.getInstance("SHA-256");
    long total = 0;
    byte[] buffer = new byte[65536];
    try (FSDataInputStream in = fs.open(target)) {
      int n;
      while ((n = in.read(buffer)) > 0) {
        total += n;
        if (total > LENGTH + 65536L) {
          throw new IllegalStateException("owned hash byte bound");
        }
        digest.update(buffer, 0, n);
      }
    }
    // Only explicit restoration resets atime, after the native window is over.
    // Ordinary witness hashes leave their internal read visible to the observer.
    if (restoreAtime != null) {
      fs.setTimes(target, -1, restoreAtime);
    }
    HdfsLocatedFileStatus s = fs.getClient().getLocatedFileInfo(target.toString(), false);
    LocatedBlocks blocks = s.getLocatedBlocks();
    System.out.println(String.join("\t", "file", target.toString(),
        Long.toString(s.getFileId()), Long.toString(s.getLen()),
        Long.toString(s.getModificationTime()), Long.toString(s.getAccessTime()),
        s.getOwner(), s.getGroup(), String.format(java.util.Locale.ROOT, "%04o",
            s.getPermission().toShort()), Short.toString(s.getReplication()),
        Long.toString(s.getBlockSize()), Boolean.toString(blocks.isUnderConstruction()),
        Boolean.toString(blocks.isLastBlockComplete()), Long.toString(total),
        HexFormat.of().formatHex(digest.digest())));
    for (LocatedBlock block : blocks.getLocatedBlocks()) {
      System.out.println(String.join("\t", "block", block.getBlock().getBlockPoolId(),
          Long.toString(block.getBlock().getBlockId()),
          Long.toString(block.getBlock().getGenerationStamp()),
          Long.toString(block.getStartOffset()), Long.toString(block.getBlockSize()),
          Boolean.toString(block.isCorrupt())));
    }
  }
}
