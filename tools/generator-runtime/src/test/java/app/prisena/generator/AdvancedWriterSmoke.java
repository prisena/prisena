package app.prisena.generator;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.io.BufferedWriter;
import java.io.IOException;
import java.io.OutputStreamWriter;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.LocalDate;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.TimeUnit;
import org.apache.avro.generic.GenericRecord;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.hive.ql.exec.vector.BytesColumnVector;
import org.apache.hadoop.hive.ql.exec.vector.DecimalColumnVector;
import org.apache.hadoop.hive.ql.exec.vector.LongColumnVector;
import org.apache.hudi.common.bloom.BloomFilter;
import org.apache.hudi.common.bloom.BloomFilterFactory;
import org.apache.orc.OrcFile;
import org.apache.orc.OrcProto;
import org.apache.orc.impl.RecordReaderImpl;
import org.apache.parquet.avro.AvroParquetReader;
import org.apache.parquet.column.page.DataPage;
import org.apache.parquet.hadoop.ParquetFileReader;

/** Real subprocess generation, native footer/stream/page observations, and full typed row drain. */
public final class AdvancedWriterSmoke {
  private static final ObjectMapper JSON = new ObjectMapper();
  private static final String PREFIX = "quote \" comma, pipe| 中文 café ";
  private static final int SMALL_ROWS = 2003;
  private static final int INDEX_ROWS = 16387;
  private static final int LAYOUT_ROWS = 16387;
  private static final int STRIPE_ROWS = 80003;
  private static final int WIDE_TEXT = 1536;
  private static final String SCHEMA = "{\"schema\":[{\"name\":\"g_key\",\"kind\":\"long\"},"
      + "{\"name\":\"g_text\",\"kind\":\"string\"},{\"name\":\"g_date\",\"kind\":\"date\"},"
      + "{\"name\":\"g_amount\",\"kind\":\"decimal\",\"precision\":15,\"scale\":2},"
      + "{\"name\":\"g_row\",\"kind\":\"int\"}],\"primaryKey\":[\"g_key\"]}";

  private record OrcPhysical(int stripes, int compressionBuffer, int rowIndexStride,
                             long indexEntries, Set<Integer> bloomColumns, long keyBloomBits,
                             int keyBloomHashes, long bytes) {}
  private record HudiPhysical(int files, int rowGroups, int textPages, int bloomFiles,
                              long metadataRows, long bytes) {}
  private final Path runtime;
  private final Path root;
  private final List<ObjectNode> observations = new ArrayList<>();

  private AdvancedWriterSmoke(Path runtime, Path root) {
    this.runtime = runtime;
    this.root = root;
  }

  public static void main(String[] args) throws Exception {
    if (args.length != 2) throw new IllegalArgumentException("<prepared-runtime-directory> <new-output-directory>");
    Path root = Path.of(args[1]).toAbsolutePath();
    Files.createDirectory(root);
    var smoke = new AdvancedWriterSmoke(Path.of(args[0]).toAbsolutePath(), root);
    smoke.run();
    JSON.writerWithDefaultPrettyPrinter().writeValue(root.resolve("observations.json").toFile(), smoke.observations);
    System.out.println("PASS: protocol 2 ORC/Hudi codecs, physical options, typed rows, duplicate occurrences, and rejection boundaries");
  }

  private void run() throws Exception {
    protocolRejections();
    for (String codec : List.of("none", "zlib", "snappy", "zstd")) {
      ObjectNode options = orc().put("compression", codec).put("bufferKiB", 4).put("rowIndexStride", 1000);
      checkOrc("orc-codec-" + codec, options, SMALL_ROWS, 96);
    }
    OrcPhysical largeBuffer = checkOrc("orc-buffer-256", orc().put("bufferKiB", 256), SMALL_ROWS, 96);
    require(largeBuffer.compressionBuffer == 256 * 1024, "ORC 256 KiB compression buffer in Postscript");
    OrcPhysical oddBuffer = checkOrc("orc-buffer-5", orc().put("bufferKiB", 5), SMALL_ROWS, 96);
    require(oddBuffer.compressionBuffer == 5 * 1024, "ORC accepts non-power-of-two compression buffers without rounding");
    OrcPhysical withoutIndex = checkOrc("orc-no-index", orc().put("rowIndexStride", 0), INDEX_ROWS, 96);
    OrcPhysical indexed = checkOrc("orc-index", orc().put("rowIndexStride", 1000), INDEX_ROWS, 96);
    require(withoutIndex.indexEntries == 0 && indexed.indexEntries > 0, "ORC Row Index enable/disable must change actual streams");
    OrcPhysical bloomKeys = checkOrc("orc-bloom-keys", orc().put("rowIndexStride", 1000).put("bloomColumns", "keys"), INDEX_ROWS, 96);
    OrcPhysical bloomAll = checkOrc("orc-bloom-all", orc().put("rowIndexStride", 1000).put("bloomColumns", "all"), INDEX_ROWS, 96);
    require(bloomKeys.bloomColumns.equals(Set.of(1)) && bloomAll.bloomColumns.equals(Set.of(1, 2, 3, 4, 5)), "ORC selected Bloom columns");
    OrcPhysical lowFpp = checkOrc("orc-bloom-fpp-low", orc().put("rowIndexStride", 1000).put("bloomColumns", "keys").put("bloomFpp", 0.0001), INDEX_ROWS, 96);
    OrcPhysical highFpp = checkOrc("orc-bloom-fpp-high", orc().put("rowIndexStride", 1000).put("bloomColumns", "keys").put("bloomFpp", 0.1), INDEX_ROWS, 96);
    require(lowFpp.keyBloomBits > highFpp.keyBloomBits && lowFpp.keyBloomHashes > highFpp.keyBloomHashes, "ORC FPP must change serialized Bloom bitset/hash count");
    OrcPhysical smallStripes = checkOrc("orc-stripes-1", orc().put("compression", "none").put("stripeMiB", 1), STRIPE_ROWS, WIDE_TEXT);
    OrcPhysical largeStripes = checkOrc("orc-stripes-64", orc().put("compression", "none").put("stripeMiB", 64), STRIPE_ROWS, WIDE_TEXT);
    require(smallStripes.stripes > largeStripes.stripes, "ORC smaller stripe target must produce more actual stripes for varied wide rows");

    for (String codec : List.of("none", "snappy", "gzip", "zstd")) {
      checkHudi("hudi-codec-" + codec, hudi().put("compression", codec), SMALL_ROWS, 96);
    }
    HudiPhysical simple = checkHudi("hudi-simple", hudi(), INDEX_ROWS, 96);
    HudiPhysical bloom = checkHudi("hudi-bloom", hudi().put("indexType", "bloom").put("compression", "snappy"), INDEX_ROWS, 96);
    require(simple.bloomFiles == 0 && bloom.bloomFiles == bloom.files, "Hudi write-index choice must change record-key footer Bloom presence");
    HudiPhysical largeGroups = checkHudi("hudi-groups-8", hudi().put("maxFileMiB", 128).put("rowGroupMiB", 8), LAYOUT_ROWS, WIDE_TEXT);
    HudiPhysical smallGroups = checkHudi("hudi-groups-1", hudi().put("maxFileMiB", 128).put("rowGroupMiB", 1), LAYOUT_ROWS, WIDE_TEXT);
    require(smallGroups.rowGroups > largeGroups.rowGroups, "Hudi Row Group target must change actual Parquet row-group count");
    HudiPhysical smallPages = checkHudi("hudi-pages-4", hudi().put("maxFileMiB", 128).put("rowGroupMiB", 8).put("pageKiB", 4), LAYOUT_ROWS, WIDE_TEXT);
    require(smallPages.textPages > largeGroups.textPages, "Hudi page target must change actual text Data Page count");
    HudiPhysical smallFiles = checkHudi("hudi-files-1", hudi().put("maxFileMiB", 1).put("rowGroupMiB", 1), LAYOUT_ROWS, WIDE_TEXT);
    HudiPhysical largeFiles = checkHudi("hudi-files-64", hudi().put("maxFileMiB", 64).put("rowGroupMiB", 1), LAYOUT_ROWS, WIDE_TEXT);
    require(smallFiles.files > largeFiles.files, "Hudi file-size target must change actual closed file count");
  }

  private static ObjectNode orc() {
    return JSON.createObjectNode().put("compression", "zlib").put("stripeMiB", 64).put("bufferKiB", 256)
        .put("rowIndexStride", 10000).put("bloomColumns", "none").put("bloomFpp", 0.05);
  }

  private static ObjectNode hudi() {
    return JSON.createObjectNode().put("indexType", "simple").put("compression", "none")
        .put("rowGroupMiB", 8).put("pageKiB", 1024).put("maxFileMiB", 64);
  }

  private static ObjectNode header(ObjectNode options) throws Exception {
    ObjectNode result = (ObjectNode) JSON.readTree(SCHEMA);
    result.set("options", options);
    return result;
  }

  private void protocolRejections() throws Exception {
    reject("missing-marker", "orc", header(orc()), null);
    reject("wrong-marker", "orc", header(orc()), "--protocol=1");
    ObjectNode missing = header(orc()); missing.remove("options");
    reject("missing-options", "orc", missing, "--protocol=2");
    reject("unknown-options", "orc", header(orc().put("ignoredSetting", 1)), "--protocol=2");
    ObjectNode absentField = orc(); absentField.remove("stripeMiB");
    reject("missing-field", "orc", header(absentField), "--protocol=2");
    reject("unknown-codec", "orc", header(orc().put("compression", "fallback")), "--protocol=2");
    reject("fractional-integer", "orc", header(orc().put("bufferKiB", 4.5)), "--protocol=2");
    reject("invalid-stride", "orc", header(orc().put("rowIndexStride", 999)), "--protocol=2");
    reject("bloom-without-index", "orc", header(orc().put("rowIndexStride", 0).put("bloomColumns", "keys")), "--protocol=2");
    reject("invalid-fpp", "orc", header(orc().put("bloomFpp", 0.0)), "--protocol=2");
    reject("hudi-invalid-index", "hudi", header(hudi().put("indexType", "record_index")), "--protocol=2");
    reject("hudi-file-smaller-than-group", "hudi", header(hudi().put("maxFileMiB", 1)), "--protocol=2");
    reject("hudi-invalid-page", "hudi", header(hudi().put("pageKiB", 2)), "--protocol=2");
    String duplicate = JSON.writeValueAsString(header(orc())).replace("\"bufferKiB\":256", "\"bufferKiB\":4,\"bufferKiB\":256");
    Path output = root.resolve("reject-duplicate-option");
    require(invoke("reject-duplicate-option", "orc", output, duplicate, 0, 0, "--protocol=2") != 0, "duplicate options rejected");
    require(!Files.exists(output), "duplicate options created output");
    System.out.println("PASS: 14 protocol/header rejection cases left no output");
  }

  private void reject(String name, String format, JsonNode header, String marker) throws Exception {
    Path output = root.resolve("reject-" + name);
    require(invoke("reject-" + name, format, output, JSON.writeValueAsString(header), 0, 0, marker) != 0, name + " must fail");
    require(!Files.exists(output), name + " created output before rejecting the contract");
  }

  private int invoke(String name, String format, Path output, String header, int rows, int width, String marker) throws Exception {
    Path work = root.resolve("work-" + name);
    Files.createDirectory(work);
    List<String> command = format.equals("orc")
        ? new ArrayList<>(List.of(runtime.resolveSibling("orc-generator").resolve("prisena-orc-writer").toString(),
            format, output.toString(), "orders"))
        : new ArrayList<>(List.of(runtime.resolve("runtime/bin/java").toString(), "-Xmx512m",
        "-Djava.awt.headless=true", "-Dfile.encoding=UTF-8", "-Djava.io.tmpdir=" + work, "-Duser.home=" + work,
        "-jar", runtime.resolve("generator-writers.jar").toString(), format, output.toString(), "orders"));
    if (marker != null) command.add(marker);
    Path diagnostic = root.resolve(name + "-stderr.txt");
    Path progress = root.resolve(name + "-progress.ndjson");
    ProcessBuilder builder = new ProcessBuilder(command).directory(work.toFile())
        .redirectError(diagnostic.toFile()).redirectOutput(progress.toFile());
    builder.environment().clear();
    builder.environment().put("PATH", "/nonexistent");
    builder.environment().put("LANG", "en_US.UTF-8");
    Process child = builder.start();
    IOException writeFailure = null;
    try (BufferedWriter input = new BufferedWriter(new OutputStreamWriter(child.getOutputStream(), StandardCharsets.UTF_8))) {
      input.write(header); input.newLine();
      for (int row = 0; row < rows; row++) {
        input.write(JSON.writeValueAsString(List.of(row % 1000L, variedText(row, width), date(row).toString(), amount(row), row)));
        input.newLine();
      }
    } catch (IOException error) {
      writeFailure = error;
    }
    if (!child.waitFor(300, TimeUnit.SECONDS)) {
      child.destroyForcibly(); child.waitFor();
      throw new AssertionError(name + " exceeded the bounded test timeout");
    }
    if (child.exitValue() == 0) {
      require(writeFailure == null, name + " closed its input before all rows were sent");
      long previous = 0;
      for (String line : Files.readAllLines(progress)) {
        long count = JSON.readTree(line).path("rowsWritten").asLong(-1);
        require(count >= previous && count <= rows, name + " invalid acknowledged progress");
        previous = count;
      }
      require(previous == rows, name + " did not acknowledge every row");
    } else if (rows > 0) {
      throw new AssertionError(name + " helper failed: " + Files.readString(diagnostic));
    }
    return child.exitValue();
  }

  private OrcPhysical checkOrc(String name, ObjectNode options, int rows, int width) throws Exception {
    Path output = root.resolve(name + ".orc");
    require(invoke(name, "orc", output, JSON.writeValueAsString(header(options)), rows, width, "--protocol=2") == 0, name);
    Set<Integer> bloomColumns = new HashSet<>();
    long indexEntries = 0;
    long bloomBits = 0;
    int bloomHashes = 0;
    int stripes, buffer, stride;
    try (var file = OrcFile.createReader(hadoop(output), OrcFile.readerOptions(configuration()));
         var reader = file.rows();
         var detail = (RecordReaderImpl) file.rows()) {
      require(file.getNumberOfRows() == rows, name + " footer row count");
      require(file.getCompressionKind().name().equalsIgnoreCase(options.path("compression").asText()), name + " actual ORC compression");
      buffer = file.getCompressionSize();
      if (!options.path("compression").asText().equals("none")) require(buffer == options.path("bufferKiB").asInt() * 1024, name + " actual compression buffer size");
      stride = file.getRowIndexStride();
      require(stride == options.path("rowIndexStride").asInt(), name + " footer Row Index stride");
      stripes = file.getStripes().size();
      boolean[] included = new boolean[file.getSchema().getMaximumId() + 1];
      Arrays.fill(included, true);
      for (int stripe = 0; stripe < stripes; stripe++) {
        var footer = detail.readStripeFooter(file.getStripes().get(stripe));
        boolean rowIndexPresent = false;
        for (var stream : footer.getStreamsList()) {
          if (stream.getKind() == OrcProto.Stream.Kind.ROW_INDEX) rowIndexPresent = true;
          if (stream.getKind() == OrcProto.Stream.Kind.BLOOM_FILTER || stream.getKind() == OrcProto.Stream.Kind.BLOOM_FILTER_UTF8) bloomColumns.add(stream.getColumn());
        }
        require(rowIndexPresent == (stride != 0), name + " actual Row Index stream presence");
        if (stride > 0) {
          var indexes = detail.readRowIndex(stripe, included, included);
          var keyIndex = indexes.getRowGroupIndex()[1];
          int expected = (int) ((file.getStripes().get(stripe).getNumberOfRows() + stride - 1) / stride);
          require(keyIndex != null && keyIndex.getEntryCount() == expected, name + " key Row Index entries");
          indexEntries += keyIndex.getEntryCount();
          var keyBloom = indexes.getBloomFilterIndex()[1];
          if (keyBloom != null && keyBloom.getBloomFilterCount() > 0 && bloomBits == 0) {
            var filter = keyBloom.getBloomFilter(0);
            bloomBits = filter.getBitsetCount() * 64L + filter.getUtf8Bitset().size() * 8L;
            bloomHashes = filter.getNumHashFunctions();
          }
        }
      }
      Set<Integer> expectedBloom = switch (options.path("bloomColumns").asText()) {
        case "keys" -> Set.of(1);
        case "all" -> Set.of(1, 2, 3, 4, 5);
        default -> Set.of();
      };
      require(bloomColumns.equals(expectedBloom), name + " actual Bloom stream columns " + bloomColumns);
      var batch = file.getSchema().createRowBatch();
      int rowNumber = 0;
      while (reader.nextBatch(batch)) {
        for (int row = 0; row < batch.size; row++, rowNumber++) {
          int id = (int) ((LongColumnVector) batch.cols[4]).vector[at(batch.cols[4], row)];
          require(id == rowNumber, name + " row order/occurrence");
          require(((LongColumnVector) batch.cols[0]).vector[at(batch.cols[0], row)] == id % 1000L, name + " duplicate key fidelity");
          BytesColumnVector text = (BytesColumnVector) batch.cols[1];
          int position = at(text, row);
          require(new String(text.vector[position], text.start[position], text.length[position], StandardCharsets.UTF_8).equals(variedText(id, width)), name + " UTF-8 text");
          require(((LongColumnVector) batch.cols[2]).vector[at(batch.cols[2], row)] == date(id).toEpochDay(), name + " date");
          require(((DecimalColumnVector) batch.cols[3]).vector[at(batch.cols[3], row)].getHiveDecimal().bigDecimalValue().compareTo(new BigDecimal(amount(id))) == 0, name + " decimal");
        }
      }
      require(rowNumber == rows, name + " complete row drain");
    }
    OrcPhysical result = new OrcPhysical(stripes, buffer, stride, indexEntries, Set.copyOf(bloomColumns), bloomBits, bloomHashes, Files.size(output));
    observe(name, options, rows, result);
    return result;
  }

  private HudiPhysical checkHudi(String name, ObjectNode options, int rows, int width) throws Exception {
    Path output = root.resolve(name);
    require(invoke(name, "hudi", output, JSON.writeValueAsString(header(options)), rows, width, "--protocol=2") == 0, name);
    List<Path> commits;
    try (var files = Files.list(output.resolve(".hoodie"))) { commits = files.filter(file -> file.toString().endsWith(".commit")).toList(); }
    require(commits.size() == 1, name + " one completed COW commit");
    String properties = Files.readString(output.resolve(".hoodie/hoodie.properties"));
    require(properties.contains("hoodie.table.version=6") && properties.contains("hoodie.timeline.layout.version=1")
        && properties.contains("hoodie.table.type=COPY_ON_WRITE"), name + " admitted Hudi contract");
    require(!Files.exists(output.resolve(".hoodie/metadata")), name + " metadata table remains disabled");
    JsonNode writes = JSON.readTree(Files.readString(commits.get(0))).path("partitionToWriteStats").path("");
    require(writes.isArray() && !writes.isEmpty(), name + " completed active file inventory");
    boolean[] seen = new boolean[rows];
    int drained = 0, groups = 0, pages = 0, bloomFiles = 0;
    long metadataRows = 0, bytes = 0;
    String codec = options.path("compression").asText().equals("none") ? "UNCOMPRESSED" : options.path("compression").asText().toUpperCase(java.util.Locale.ROOT);
    for (JsonNode write : writes) {
      Path relative = Path.of(write.path("path").asText());
      require(!relative.isAbsolute() && !relative.startsWith(".."), name + " relative member path");
      Path file = output.resolve(relative);
      bytes += Files.size(file);
      metadataRows += write.path("numWrites").asLong(-1);
      BloomFilter recordKeys = null;
      try (ParquetFileReader parquet = ParquetFileReader.open(configuration(), hadoop(file))) {
        Map<String, String> metadata = parquet.getFooter().getFileMetaData().getKeyValueMetaData();
        String serialized = metadata.get("org.apache.hudi.bloomfilter");
        if (serialized == null) serialized = metadata.get("com.uber.hoodie.bloomfilter");
        require((serialized != null) == options.path("indexType").asText().equals("bloom"), name + " actual Hudi footer Bloom presence");
        if (serialized != null) {
          bloomFiles++;
          recordKeys = BloomFilterFactory.fromString(serialized, metadata.getOrDefault("hoodie_bloom_filter_type_code", "SIMPLE"));
        }
        groups += parquet.getRowGroups().size();
        for (var group : parquet.getRowGroups()) {
          for (var column : group.getColumns()) require(column.getCodec().name().equals(codec), name + " actual Parquet codec");
        }
        var textColumn = parquet.getFooter().getFileMetaData().getSchema().getColumnDescription(new String[]{"g_text"});
        for (var group = parquet.readNextRowGroup(); group != null; group = parquet.readNextRowGroup()) {
          long values = 0;
          var reader = group.getPageReader(textColumn);
          for (DataPage page; (page = reader.readPage()) != null;) { pages++; values += page.getValueCount(); }
          require(values == group.getRowCount(), name + " physical Data Page row accounting");
        }
      }
      try (var reader = AvroParquetReader.<GenericRecord>builder(hadoop(file)).withConf(configuration()).build()) {
        for (GenericRecord row; (row = reader.read()) != null;) {
          int id = ((Number) row.get("g_row")).intValue();
          require(id >= 0 && id < rows && !seen[id], name + " dropped/duplicated source occurrence");
          seen[id] = true; drained++;
          require(((Number) row.get("g_key")).longValue() == id % 1000L, name + " duplicate key fidelity");
          require(row.get("g_text").toString().equals(variedText(id, width)), name + " UTF-8 text");
          require(((Number) row.get("g_date")).longValue() == date(id).toEpochDay(), name + " date");
          ByteBuffer value = ((ByteBuffer) row.get("g_amount")).duplicate();
          byte[] data = new byte[value.remaining()]; value.get(data);
          require(new BigDecimal(new BigInteger(data), 2).compareTo(new BigDecimal(amount(id))) == 0, name + " decimal");
          if (recordKeys != null) require(recordKeys.mightContain("g_key:" + id % 1000L), name + " Hudi record-key Bloom false negative");
        }
      }
    }
    require(drained == rows && metadataRows == rows, name + " exact rows and completed commit accounting; no deduplication");
    HudiPhysical result = new HudiPhysical(writes.size(), groups, pages, bloomFiles, metadataRows, bytes);
    observe(name, options, rows, result);
    return result;
  }

  private void observe(String name, ObjectNode options, int rows, Object physical) throws Exception {
    ObjectNode value = JSON.createObjectNode().put("case", name).put("rowsReadBack", rows);
    value.set("options", options.deepCopy());
    value.set("physical", JSON.valueToTree(physical));
    observations.add(value);
    JSON.writerWithDefaultPrettyPrinter().writeValue(root.resolve("observations.json").toFile(), observations);
    System.out.println(JSON.writeValueAsString(value));
  }

  private static Configuration configuration() {
    Configuration conf = new Configuration(false);
    conf.set("fs.defaultFS", "file:///");
    conf.set("fs.file.impl", GeneratorWriters.GeneratorLocalFileSystem.class.getName());
    return conf;
  }

  private static org.apache.hadoop.fs.Path hadoop(Path path) { return new org.apache.hadoop.fs.Path(path.toUri()); }
  private static int at(org.apache.hadoop.hive.ql.exec.vector.ColumnVector column, int row) { return column.isRepeating ? 0 : row; }
  private static LocalDate date(int row) { return LocalDate.of(1992, 1, 1).plusDays(row % 2000); }
  private static String amount(int row) { return row % 3 == 0 ? "9999999999999.99" : row % 3 == 1 ? "-12345.67" : "0.00"; }
  private static void require(boolean condition, String message) { if (!condition) throw new AssertionError(message); }

  private static String variedText(int row, int width) {
    StringBuilder result = new StringBuilder(PREFIX.length() + width + 16).append(PREFIX).append(row).append(':');
    long state = (row + 1L) * 0x9e3779b97f4a7c15L;
    for (int i = 0; i < width; i++) {
      state ^= state << 13; state ^= state >>> 7; state ^= state << 17;
      result.append((char) ('!' + Long.remainderUnsigned(state, 90)));
    }
    return result.toString();
  }
}
