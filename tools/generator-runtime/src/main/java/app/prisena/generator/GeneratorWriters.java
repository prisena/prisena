package app.prisena.generator;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.math.BigDecimal;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.time.LocalDate;
import java.util.ArrayList;
import java.util.EnumSet;
import java.util.List;
import java.util.Locale;
import java.util.Properties;
import java.util.Set;
import org.apache.avro.LogicalTypes;
import org.apache.avro.Schema;
import org.apache.avro.generic.GenericData;
import org.apache.avro.generic.GenericRecord;
import org.apache.hadoop.conf.Configuration;
import org.apache.hadoop.fs.Path;
import org.apache.hadoop.hive.common.type.HiveDecimal;
import org.apache.hadoop.hive.ql.exec.vector.BytesColumnVector;
import org.apache.hadoop.hive.ql.exec.vector.DecimalColumnVector;
import org.apache.hadoop.hive.ql.exec.vector.LongColumnVector;
import org.apache.hadoop.hive.ql.exec.vector.VectorizedRowBatch;
import org.apache.hudi.client.HoodieJavaWriteClient;
import org.apache.hudi.client.WriteStatus;
import org.apache.hudi.client.common.HoodieJavaEngineContext;
import org.apache.hudi.common.engine.EngineType;
import org.apache.hudi.common.config.HoodieStorageConfig;
import org.apache.hudi.common.model.HoodieAvroPayload;
import org.apache.hudi.common.model.HoodieAvroRecord;
import org.apache.hudi.common.model.HoodieKey;
import org.apache.hudi.common.model.HoodieRecord;
import org.apache.hudi.common.model.HoodieTableType;
import org.apache.hudi.common.table.HoodieTableMetaClient;
import org.apache.hudi.common.util.Option;
import org.apache.hudi.config.HoodieIndexConfig;
import org.apache.hudi.config.HoodieWriteConfig;
import org.apache.hudi.hadoop.fs.HadoopFSUtils;
import org.apache.hudi.index.HoodieIndex;
import org.apache.orc.CompressionKind;
import org.apache.orc.OrcFile;
import org.apache.orc.TypeDescription;
import org.apache.orc.Writer;

/** Process-isolated, bounded writers. The invoking native owner supplies every path and row. */
public final class GeneratorWriters {
  private static final ObjectMapper JSON = new ObjectMapper()
      .enable(com.fasterxml.jackson.core.JsonParser.Feature.STRICT_DUPLICATE_DETECTION);
  private static final int BATCH_ROWS = 8192;
  private static final int MAX_LINE_CHARS = 65536;
  private static final long MAX_ROWS = 6_100_000;
  private static PrintStream protocol;

  private record Column(String name, String kind, int precision, int scale) {}
  private record Header(List<Column> columns, List<String> primaryKey, GenerationOptions options) {}

  /** Hadoop's raw local implementation lacks the scheme method required by Hudi. */
  public static final class GeneratorLocalFileSystem extends org.apache.hadoop.fs.RawLocalFileSystem {
    @Override
    public String getScheme() { return "file"; }

    @Override
    public void setPermission(Path path, org.apache.hadoop.fs.permission.FsPermission permission) throws java.io.IOException {
      // RawLocalFileSystem otherwise shells out to chmod when Hadoop's JNI library is absent.
      var ordered = java.nio.file.attribute.PosixFilePermission.values();
      var permissions = EnumSet.noneOf(java.nio.file.attribute.PosixFilePermission.class);
      int bits = permission.toShort();
      for (int index = 0; index < 9; index++) if ((bits & (1 << (8 - index))) != 0) permissions.add(ordered[index]);
      Files.setPosixFilePermissions(pathToFile(path).toPath(), permissions);
    }

    @Override
    public org.apache.hadoop.fs.FileStatus getFileStatus(Path path) throws java.io.IOException {
      java.nio.file.Path local = pathToFile(path).toPath();
      try {
        var attributes = Files.readAttributes(local, java.nio.file.attribute.PosixFileAttributes.class);
        int bits = 0;
        var ordered = java.nio.file.attribute.PosixFilePermission.values();
        for (int index = 0; index < 9; index++) if (attributes.permissions().contains(ordered[index])) bits |= 1 << (8 - index);
        return new org.apache.hadoop.fs.FileStatus(attributes.size(), attributes.isDirectory(), 1,
            getDefaultBlockSize(path), attributes.lastModifiedTime().toMillis(), attributes.lastAccessTime().toMillis(),
            new org.apache.hadoop.fs.permission.FsPermission((short) bits), attributes.owner().getName(),
            attributes.group().getName(), path.makeQualified(getUri(), getWorkingDirectory()));
      } catch (java.nio.file.NoSuchFileException error) {
        throw new java.io.FileNotFoundException(path.toString());
      }
    }
  }

  private GeneratorWriters() {}

  public static void main(String[] args) {
    // Third-party libraries may write to System.out. Reserve the original stream for protocol.
    protocol = System.out;
    System.setOut(System.err);
    System.setProperty("org.slf4j.simpleLogger.defaultLogLevel", "warn");
    System.setProperty("org.slf4j.simpleLogger.logFile", "System.err");
    try {
      if (args.length == 1 && args[0].equals("--version")) {
        protocol.println("prisena-generator-writers/2 orc/2.2.0 hudi/0.15.0 protocol/2");
        return;
      }
      if (args.length != 4 || !args[3].equals("--protocol=2") || !List.of("orc", "hudi").contains(args[0])
          || !args[2].matches("region|nation|supplier|customer|part|partsupp|orders|lineitem")) {
        throw new IllegalArgumentException("expected <orc|hudi> <new-output-path> <tpch-table> --protocol=2");
      }
      java.nio.file.Path output = java.nio.file.Path.of(args[1]).toAbsolutePath().normalize();
      if (Files.exists(output, LinkOption.NOFOLLOW_LINKS)) {
        throw new IllegalArgumentException("output already exists");
      }
      if (!Files.isDirectory(output.getParent(), LinkOption.NOFOLLOW_LINKS)) {
        throw new IllegalArgumentException("output parent does not exist");
      }
      try (BufferedReader input = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8))) {
        Header header = readHeader(input, args[0]);
        if (args[0].equals("orc")) writeOrc(input, header, output);
        else writeHudi(input, header, output, args[2]);
      }
    } catch (Throwable error) {
      System.err.println("Generator writer failed: " + error.getClass().getSimpleName() + ": " + error.getMessage());
      error.printStackTrace(System.err);
      System.exit(1);
    }
  }

  private static String boundedLine(BufferedReader input) throws Exception {
    StringBuilder line = new StringBuilder(512);
    for (int ch; (ch = input.read()) != -1;) {
      if (ch == '\n') return line.toString();
      if (ch != '\r') line.append((char) ch);
      if (line.length() > MAX_LINE_CHARS) throw new IllegalArgumentException("input line exceeds limit");
    }
    return line.isEmpty() ? null : line.toString();
  }

  private static Header readHeader(BufferedReader input, String format) throws Exception {
    String line = boundedLine(input);
    if (line == null) throw new IllegalArgumentException("missing schema");
    JsonNode root = JSON.readTree(line);
    GenerationOptions.exactFields(root, Set.of("schema", "primaryKey", "options"));
    GenerationOptions options = GenerationOptions.parse(format, root.get("options"));
    JsonNode fields = root.path("schema");
    if (!fields.isArray() || fields.isEmpty() || fields.size() > 32) {
      throw new IllegalArgumentException("invalid schema width");
    }
    List<Column> columns = new ArrayList<>();
    for (JsonNode field : fields) {
      String name = field.path("name").asText();
      String kind = field.path("kind").asText();
      int precision = field.path("precision").asInt(0);
      int scale = field.path("scale").asInt(0);
      if (!name.matches("[a-z][a-z0-9_]{0,63}") || columns.stream().anyMatch(c -> c.name.equals(name))
          || !List.of("int", "long", "string", "date", "decimal").contains(kind)
          || (kind.equals("decimal") && (precision < 1 || precision > 18 || scale < 0 || scale > precision))) {
        throw new IllegalArgumentException("invalid schema field");
      }
      columns.add(new Column(name, kind, precision, scale));
    }
    JsonNode keys = root.path("primaryKey");
    if (!keys.isArray() || keys.isEmpty() || keys.size() > 2) throw new IllegalArgumentException("invalid primary key");
    List<String> primaryKey = new ArrayList<>();
    for (JsonNode key : keys) {
      if (!key.isTextual() || columns.stream().noneMatch(c -> c.name.equals(key.asText()))
          || primaryKey.contains(key.asText())) throw new IllegalArgumentException("invalid primary key field");
      primaryKey.add(key.asText());
    }
    return new Header(List.copyOf(columns), List.copyOf(primaryKey), options);
  }

  private static JsonNode nextRow(BufferedReader input, Header header, long count) throws Exception {
    String line = boundedLine(input);
    if (line == null) return null;
    if (count >= MAX_ROWS) throw new IllegalArgumentException("row count exceeds TPC-H SF1 bound");
    JsonNode row = JSON.readTree(line);
    if (!row.isArray() || row.size() != header.columns.size()) throw new IllegalArgumentException("invalid row width");
    for (int i = 0; i < row.size(); i++) {
      JsonNode value = row.get(i);
      Column column = header.columns.get(i);
      if (column.kind.equals("int") ? !value.isIntegralNumber() || !value.canConvertToInt()
          : column.kind.equals("long") ? !value.isIntegralNumber() || !value.canConvertToLong()
          : !value.isTextual()) throw new IllegalArgumentException("invalid value type for " + column.name);
      if (column.kind.equals("decimal")) decimal(value, column);
      if (column.kind.equals("date")) LocalDate.parse(value.textValue());
    }
    return row;
  }

  private static BigDecimal decimal(JsonNode value, Column column) {
    BigDecimal number = new BigDecimal(value.textValue()).setScale(column.scale);
    if (number.precision() > column.precision) throw new IllegalArgumentException("decimal precision exceeds schema");
    return number;
  }

  private static Configuration localConfiguration() {
    Configuration conf = new Configuration(false);
    conf.set("fs.defaultFS", "file:///");
    conf.set("fs.file.impl", GeneratorLocalFileSystem.class.getName());
    conf.setBoolean("fs.file.impl.disable.cache", true);
    conf.set("io.compression.codecs", "org.apache.hadoop.io.compress.DefaultCodec");
    return conf;
  }

  private static void progress(long rows) {
    protocol.println("{\"rowsWritten\":" + rows + "}");
    protocol.flush();
    if (protocol.checkError()) throw new IllegalStateException("progress pipe closed");
  }

  private static void writeOrc(BufferedReader input, Header header, java.nio.file.Path output) throws Exception {
    GenerationOptions.Orc options = (GenerationOptions.Orc) header.options;
    TypeDescription schema = TypeDescription.createStruct();
    for (Column column : header.columns) {
      TypeDescription type = switch (column.kind) {
        case "int" -> TypeDescription.createInt();
        case "long" -> TypeDescription.createLong();
        case "string" -> TypeDescription.createString();
        case "date" -> TypeDescription.createDate();
        case "decimal" -> TypeDescription.createDecimal().withPrecision(column.precision).withScale(column.scale);
        default -> throw new IllegalArgumentException("unsupported field");
      };
      schema.addField(column.name, type);
    }
    Configuration conf = localConfiguration();
    long rows = 0;
    VectorizedRowBatch batch = schema.createRowBatch(BATCH_ROWS);
    String bloomColumns = switch (options.bloomColumns()) {
      case "keys" -> String.join(",", header.primaryKey);
      case "all" -> String.join(",", header.columns.stream().map(Column::name).toList());
      default -> "";
    };
    try (Writer writer = OrcFile.createWriter(new Path(output.toUri()), OrcFile.writerOptions(conf)
        .setSchema(schema).compress(CompressionKind.valueOf(options.compression().toUpperCase(Locale.ROOT)))
        .stripeSize(options.stripeMiB() * 1024L * 1024).bufferSize(options.bufferKiB() * 1024).enforceBufferSize()
        .rowIndexStride(options.rowIndexStride()).bloomFilterColumns(bloomColumns).bloomFilterFpp(options.bloomFpp())
        .overwrite(false))) {
      for (JsonNode row; (row = nextRow(input, header, rows)) != null;) {
        int index = batch.size++;
        for (int i = 0; i < header.columns.size(); i++) {
          Column column = header.columns.get(i);
          JsonNode value = row.get(i);
          switch (column.kind) {
            case "int", "long" -> ((LongColumnVector) batch.cols[i]).vector[index] = value.longValue();
            case "date" -> ((LongColumnVector) batch.cols[i]).vector[index] = LocalDate.parse(value.textValue()).toEpochDay();
            case "decimal" -> ((DecimalColumnVector) batch.cols[i]).vector[index].set(HiveDecimal.create(decimal(value, column)));
            case "string" -> ((BytesColumnVector) batch.cols[i]).setVal(index, value.textValue().getBytes(StandardCharsets.UTF_8));
            default -> throw new IllegalArgumentException("unsupported field");
          }
        }
        rows++;
        if (batch.size == BATCH_ROWS) {
          writer.addRowBatch(batch);
          batch.reset();
          progress(rows);
        }
      }
      if (batch.size > 0) writer.addRowBatch(batch);
    }
    progress(rows);
  }

  private static Schema avroSchema(Header header, String table) {
    Schema schema = Schema.createRecord(table, null, "app.prisena.tpch", false);
    List<Schema.Field> fields = new ArrayList<>();
    for (Column column : header.columns) {
      Schema type = switch (column.kind) {
        case "int" -> Schema.create(Schema.Type.INT);
        case "long" -> Schema.create(Schema.Type.LONG);
        case "string" -> Schema.create(Schema.Type.STRING);
        case "date" -> LogicalTypes.date().addToSchema(Schema.create(Schema.Type.INT));
        case "decimal" -> LogicalTypes.decimal(column.precision, column.scale).addToSchema(Schema.create(Schema.Type.BYTES));
        default -> throw new IllegalArgumentException("unsupported field");
      };
      fields.add(new Schema.Field(column.name, type));
    }
    schema.setFields(fields);
    return schema;
  }

  private static void writeHudi(BufferedReader input, Header header, java.nio.file.Path output, String table) throws Exception {
    GenerationOptions.Hudi options = (GenerationOptions.Hudi) header.options;
    Schema schema = avroSchema(header, table);
    var storage = HadoopFSUtils.getStorageConf(localConfiguration());
    Properties properties = new Properties();
    properties.setProperty("hoodie.table.version", "6");
    properties.setProperty("hoodie.timeline.layout.version", "1");
    properties.setProperty("hoodie.metadata.enable", "false");
    properties.setProperty("hoodie.auto.commit", "false");
    properties.setProperty("_.hoodie.allow.multi.write.on.same.instant", "true");
    properties.setProperty("hoodie.clean.automatic", "false");
    properties.setProperty("hoodie.archive.automatic", "false");
    properties.setProperty("hoodie.embed.timeline.server", "false");
    properties.setProperty("hoodie.write.markers.type", "DIRECT");
    properties.setProperty("hoodie.datasource.write.recordkey.field", String.join(",", header.primaryKey));
    properties.setProperty("hoodie.datasource.write.partitionpath.field", "");
    properties.setProperty("hoodie.datasource.write.keygenerator.class", "org.apache.hudi.keygen.NonpartitionedKeyGenerator");
    properties.setProperty("hoodie.combine.before.insert", "false");
    properties.setProperty("hoodie.memory.merge.max.size", "67108864");
    HoodieTableMetaClient.withPropertyBuilder().fromProperties(properties).setTableType(HoodieTableType.COPY_ON_WRITE.name())
        .setTableName(table).setPayloadClassName(HoodieAvroPayload.class.getName())
        .setTableCreateSchema(schema.toString()).setRecordKeyFields(String.join(",", header.primaryKey))
        .setPartitionFields("").setBaseFileFormat("PARQUET").setTimelineLayoutVersion(1)
        .initTable(storage, output.toString());
    HoodieStorageConfig storageConfig = HoodieStorageConfig.newBuilder()
        .parquetCompressionCodec(options.compression().equals("none") ? "UNCOMPRESSED" : options.compression().toUpperCase(Locale.ROOT))
        .parquetBlockSize(options.rowGroupMiB() * 1024 * 1024).parquetPageSize(options.pageKiB() * 1024)
        .parquetMaxFileSize(options.maxFileMiB() * 1024L * 1024).parquetBloomFilterEnable(options.indexType().equals("bloom")).build();
    HoodieWriteConfig config = HoodieWriteConfig.newBuilder().withEngineType(EngineType.JAVA).withPath(output.toString())
        .withSchema(schema.toString()).forTable(table).withParallelism(1, 1).withBulkInsertParallelism(1)
        .withAutoCommit(false).withProps(properties).withStorageConfig(storageConfig)
        .withIndexConfig(HoodieIndexConfig.newBuilder()
            .withIndexType(HoodieIndex.IndexType.valueOf(options.indexType().toUpperCase(Locale.ROOT))).build()).build();
    long rows = 0;
    List<HoodieRecord<HoodieAvroPayload>> batch = new ArrayList<>(BATCH_ROWS);
    List<WriteStatus> statuses = new ArrayList<>();
    try (HoodieJavaWriteClient<HoodieAvroPayload> client = new HoodieJavaWriteClient<>(new HoodieJavaEngineContext(storage), config)) {
      String instant = client.startCommit();
      for (JsonNode row; (row = nextRow(input, header, rows)) != null;) {
        GenericRecord record = new GenericData.Record(schema);
        for (int i = 0; i < header.columns.size(); i++) {
          Column column = header.columns.get(i);
          JsonNode value = row.get(i);
          Object typed = switch (column.kind) {
            case "int" -> value.intValue();
            case "long" -> value.longValue();
            case "string" -> value.textValue();
            case "date" -> Math.toIntExact(LocalDate.parse(value.textValue()).toEpochDay());
            case "decimal" -> ByteBuffer.wrap(decimal(value, column).unscaledValue().toByteArray());
            default -> throw new IllegalArgumentException("unsupported field");
          };
          record.put(i, typed);
        }
        StringBuilder key = new StringBuilder();
        for (String field : header.primaryKey) {
          if (!key.isEmpty()) key.append(',');
          key.append(field).append(':').append(record.get(field));
        }
        batch.add(new HoodieAvroRecord<>(new HoodieKey(key.toString(), ""), new HoodieAvroPayload(Option.of(record))));
        rows++;
        if (batch.size() == BATCH_ROWS) {
          appendHudiBatch(client, batch, instant, statuses);
          progress(rows);
        }
      }
      if (!batch.isEmpty()) appendHudiBatch(client, batch, instant, statuses);
      if (!client.commit(instant, statuses)) throw new IllegalStateException("Hudi commit failed");
    }
    progress(rows);
  }

  private static void appendHudiBatch(HoodieJavaWriteClient<HoodieAvroPayload> client,
      List<HoodieRecord<HoodieAvroPayload>> batch, String instant, List<WriteStatus> statuses) {
    List<WriteStatus> written = client.bulkInsert(batch, instant);
    for (WriteStatus status : written) {
      if (status.hasErrors()) throw new IllegalStateException("Hudi batch contains failed rows");
      // The commit retains only one small status per closed file, never successful row records.
      status.getWrittenRecordDelegates().clear();
      statuses.add(status);
    }
    batch.clear();
  }
}
