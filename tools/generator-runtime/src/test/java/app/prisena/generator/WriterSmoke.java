package app.prisena.generator;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.io.BufferedWriter;
import java.io.OutputStreamWriter;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.LocalDate;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import org.apache.avro.generic.GenericRecord;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.hive.ql.exec.vector.BytesColumnVector;
import org.apache.hadoop.hive.ql.exec.vector.DecimalColumnVector;
import org.apache.hadoop.hive.ql.exec.vector.LongColumnVector;
import org.apache.orc.OrcFile;
import org.apache.parquet.avro.AvroParquetReader;

/** Exercises the packaged executable with three batches, typed round trips, and rename. */
public final class WriterSmoke {
  private static final ObjectMapper JSON = new ObjectMapper();
  private static final int ROWS = 16387;
  private static final String TEXT = "quote \" comma, pipe| 中文";
  private static final String HEADER = "{\"schema\":[{\"name\":\"o_orderkey\",\"kind\":\"long\"},"
      + "{\"name\":\"o_status\",\"kind\":\"string\"},{\"name\":\"o_orderdate\",\"kind\":\"date\"},"
      + "{\"name\":\"o_totalprice\",\"kind\":\"decimal\",\"precision\":15,\"scale\":2},"
      + "{\"name\":\"o_priority\",\"kind\":\"int\"}],\"primaryKey\":[\"o_orderkey\"]}";

  private WriterSmoke() {}

  public static void main(String[] args) throws Exception {
    if (args.length != 2) throw new IllegalArgumentException("<prepared-runtime-directory> <new-smoke-directory>");
    Path runtime = Path.of(args[0]).toAbsolutePath();
    Path root = Path.of(args[1]).toAbsolutePath();
    Files.createDirectory(root);
    Path orc = root.resolve("orders.orc");
    Path hudi = root.resolve("hudi-staging");
    write(runtime, root, "orc", orc, ROWS, false);
    write(runtime, root, "hudi", hudi, ROWS, false);
    verifyOrc(orc);
    Path published = root.resolve("hudi-published");
    Files.move(hudi, published);
    verifyHudi(published);
    // Existing output authority is rejected without changing even an empty directory.
    Path collision = root.resolve("collision");
    Files.createDirectory(collision);
    Files.writeString(collision.resolve("sentinel"), "keep");
    write(runtime, root, "hudi", collision, 0, true);
    require(Files.readString(collision.resolve("sentinel")).equals("keep"), "collision overwrote output");
    System.out.println("PASS: bundled ORC/Hudi 16,387 rows, exact date/decimal/text/key fidelity, 3 batches, Hudi rename, collision rejection");
  }

  private static void write(Path runtime, Path root, String format, Path output, int rows, boolean expectFailure) throws Exception {
    Path temporary = root.resolve("java-temporary");
    Path home = root.resolve("java-home");
    Files.createDirectories(temporary);
    Files.createDirectories(home);
    ProcessBuilder builder = format.equals("orc")
        ? new ProcessBuilder(runtime.resolveSibling("orc-generator").resolve("prisena-orc-writer").toString(),
            format, output.toString(), "orders", "--protocol=2")
        : new ProcessBuilder(runtime.resolve("runtime/bin/java").toString(), "-Xmx512m",
        "-Djava.awt.headless=true", "-Dfile.encoding=UTF-8", "-Djava.io.tmpdir=" + temporary,
        "-Duser.home=" + home, "-jar", runtime.resolve("generator-writers.jar").toString(),
        format, output.toString(), "orders", "--protocol=2");
    builder.environment().clear();
    builder.environment().put("PATH", "/nonexistent");
    builder.redirectError(root.resolve(output.getFileName() + "-stderr.txt").toFile());
    Process process = builder.start();
    try (BufferedWriter stream = new BufferedWriter(new OutputStreamWriter(process.getOutputStream(), StandardCharsets.UTF_8))) {
      stream.write(header(format)); stream.newLine();
      for (int i = 0; i < rows; i++) {
        stream.write(JSON.writeValueAsString(List.of(i + 1, TEXT, "1998-09-01", amount(i), i % 5)));
        stream.newLine();
      }
    }
    String progress = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
    int code = process.waitFor();
    require(expectFailure ? code != 0 : code == 0, "unexpected exit for " + output + ": " + code);
    if (!expectFailure) {
      String[] lines = progress.strip().split("\n");
      require(lines.length == 3, "expected three progress batches");
      require(JSON.readTree(lines[2]).path("rowsWritten").asInt() == ROWS, "incorrect final row count");
    }
  }

  private static String header(String format) throws Exception {
    var header = (com.fasterxml.jackson.databind.node.ObjectNode) JSON.readTree(HEADER);
    var options = header.putObject("options");
    if (format.equals("orc")) {
      options.put("compression", "zlib");
      options.put("stripeMiB", 64);
      options.put("bufferKiB", 256);
      options.put("rowIndexStride", 10000);
      options.put("bloomColumns", "none");
      options.put("bloomFpp", 0.05);
    } else {
      options.put("indexType", "simple");
      options.put("compression", "none");
      options.put("rowGroupMiB", 8);
      options.put("pageKiB", 1024);
      options.put("maxFileMiB", 64);
    }
    return JSON.writeValueAsString(header);
  }

  private static String amount(int index) { return index % 2 == 0 ? "9999999999999.99" : "-12345.67"; }
  private static void require(boolean condition, String message) { if (!condition) throw new AssertionError(message); }
  private static Configuration configuration() {
    Configuration conf = new Configuration(false);
    conf.set("fs.file.impl", GeneratorWriters.GeneratorLocalFileSystem.class.getName());
    conf.set("fs.defaultFS", "file:///");
    return conf;
  }

  private static void verifyOrc(Path path) throws Exception {
    try (var file = OrcFile.createReader(new org.apache.hadoop.fs.Path(path.toUri()), OrcFile.readerOptions(configuration()));
         var reader = file.rows()) {
      require(file.getNumberOfRows() == ROWS, "ORC count");
      require(file.getSchema().toString().contains("decimal(15,2)"), "ORC decimal schema");
      var batch = file.getSchema().createRowBatch();
      int index = 0;
      while (reader.nextBatch(batch)) {
        for (int row = 0; row < batch.size; row++, index++) {
          require(((LongColumnVector) batch.cols[0]).vector[at(batch.cols[0], row)] == index + 1, "ORC key");
          BytesColumnVector text = (BytesColumnVector) batch.cols[1];
          int textRow = at(text, row);
          require(new String(text.vector[textRow], text.start[textRow], text.length[textRow], StandardCharsets.UTF_8).equals(TEXT), "ORC text");
          require(((LongColumnVector) batch.cols[2]).vector[at(batch.cols[2], row)] == LocalDate.parse("1998-09-01").toEpochDay(), "ORC date");
          require(((DecimalColumnVector) batch.cols[3]).vector[at(batch.cols[3], row)].getHiveDecimal().bigDecimalValue().toPlainString().equals(amount(index)), "ORC decimal");
          require(((LongColumnVector) batch.cols[4]).vector[at(batch.cols[4], row)] == index % 5, "ORC int");
        }
      }
      require(index == ROWS, "ORC drained count");
    }
  }

  private static int at(org.apache.hadoop.hive.ql.exec.vector.ColumnVector column, int row) {
    return column.isRepeating ? 0 : row;
  }

  private static void verifyHudi(Path path) throws Exception {
    String properties = Files.readString(path.resolve(".hoodie/hoodie.properties"));
    require(properties.contains("hoodie.table.version=6"), "Hudi version");
    require(properties.contains("hoodie.timeline.layout.version=1"), "Hudi layout");
    require(properties.contains("hoodie.table.type=COPY_ON_WRITE"), "Hudi COW");
    List<Path> commits;
    try (var files = Files.list(path.resolve(".hoodie"))) { commits = files.filter(file -> file.toString().endsWith(".commit")).toList(); }
    require(commits.size() == 1, "Hudi single completed instant");
    JsonNode commit = JSON.readTree(Files.readString(commits.get(0)));
    JsonNode writes = commit.path("partitionToWriteStats").path("");
    require(writes.size() == 3, "Hudi three closed batch files");
    Set<Long> keys = new HashSet<>();
    for (JsonNode write : writes) {
      Path relative = Path.of(write.path("path").asText());
      require(!relative.isAbsolute() && !relative.startsWith(".."), "Hudi relative path");
      try (var reader = AvroParquetReader.<GenericRecord>builder(new org.apache.hadoop.fs.Path(path.resolve(relative).toUri()))
          .withConf(configuration()).build()) {
        for (GenericRecord row; (row = reader.read()) != null;) {
          long key = ((Number) row.get("o_orderkey")).longValue();
          require(keys.add(key), "Hudi duplicate key");
          require(row.get("o_status").toString().equals(TEXT), "Hudi text");
          require(((Number) row.get("o_orderdate")).longValue() == LocalDate.parse("1998-09-01").toEpochDay(), "Hudi date");
          ByteBuffer amount = ((ByteBuffer) row.get("o_totalprice")).duplicate();
          byte[] bytes = new byte[amount.remaining()]; amount.get(bytes);
          require(new java.math.BigDecimal(new BigInteger(bytes), 2).toPlainString().equals(amount((int) key - 1)), "Hudi decimal");
          require(((Number) row.get("o_priority")).intValue() == (key - 1) % 5, "Hudi int");
        }
      }
    }
    require(keys.size() == ROWS && keys.contains(1L) && keys.contains((long) ROWS), "Hudi row/key set");
  }
}
