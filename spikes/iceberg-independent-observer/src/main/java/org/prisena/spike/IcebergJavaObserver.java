package org.prisena.spike;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import java.io.IOException;
import java.io.Serializable;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicLong;
import org.apache.iceberg.BaseTable;
import org.apache.iceberg.DeleteFile;
import org.apache.iceberg.FileContent;
import org.apache.iceberg.FileScanTask;
import org.apache.iceberg.LocationProviders;
import org.apache.iceberg.PartitionSpec;
import org.apache.iceberg.Schema;
import org.apache.iceberg.Snapshot;
import org.apache.iceberg.SortOrder;
import org.apache.iceberg.StaticTableOperations;
import org.apache.iceberg.Table;
import org.apache.iceberg.TableMetadata;
import org.apache.iceberg.TableMetadataParser;
import org.apache.iceberg.TableOperations;
import org.apache.iceberg.TableProperties;
import org.apache.iceberg.data.GenericRecord;
import org.apache.iceberg.data.IcebergGenerics;
import org.apache.iceberg.data.Record;
import org.apache.iceberg.data.parquet.GenericParquetWriter;
import org.apache.iceberg.deletes.EqualityDeleteWriter;
import org.apache.iceberg.deletes.PositionDelete;
import org.apache.iceberg.deletes.PositionDeleteWriter;
import org.apache.iceberg.exceptions.CommitFailedException;
import org.apache.iceberg.io.CloseableIterable;
import org.apache.iceberg.io.DataWriter;
import org.apache.iceberg.io.FileIO;
import org.apache.iceberg.io.InputFile;
import org.apache.iceberg.io.LocationProvider;
import org.apache.iceberg.io.OutputFile;
import org.apache.iceberg.parquet.Parquet;
import org.apache.iceberg.types.Types;
import org.apache.iceberg.util.SnapshotUtil;

/**
 * Independent acceptance observer backed only by the official Apache Iceberg
 * Java implementation. It creates v1/v2 fixtures, discards the mutable writer
 * table, reloads one explicit metadata JSON through StaticTableOperations, and
 * derives both scan inventory and rows with IcebergGenerics.
 */
public final class IcebergJavaObserver {
  private static final String OBSERVER_IMPLEMENTATION = "Apache Iceberg Java";
  private static final String OBSERVER_VERSION = "1.6.1";
  private static final Schema SCHEMA =
      new Schema(
          Types.NestedField.required(1, "id", Types.LongType.get()),
          Types.NestedField.required(2, "region", Types.StringType.get()));
  private static final List<OracleRow> SOURCE_ROWS =
      List.of(
          new OracleRow("1", "east"),
          new OracleRow("2", "east"),
          new OracleRow("3", "west"),
          new OracleRow("4", "west"));

  private IcebergJavaObserver() {}

  public static void main(String[] args) throws Exception {
    if (args.length != 1) {
      throw new IllegalArgumentException("usage: IcebergJavaObserver <empty-output-root>");
    }
    Path outputRoot = Path.of(args[0]).toAbsolutePath().normalize();
    java.nio.file.Files.createDirectories(outputRoot);
    try (var entries = java.nio.file.Files.list(outputRoot)) {
      if (entries.findAny().isPresent()) {
        throw new IllegalArgumentException("observer output root must be empty: " + outputRoot);
      }
    }

    OracleCase v1 = createAndObserve(outputRoot, "v1", 1);
    OracleCase v2 = createAndObserve(outputRoot, "v2", 2);
    Oracle oracle = new Oracle(OBSERVER_IMPLEMENTATION, OBSERVER_VERSION, List.of(v1, v2));
    ObjectMapper mapper = new ObjectMapper().enable(SerializationFeature.INDENT_OUTPUT);
    mapper.writeValue(outputRoot.resolve("oracle.json").toFile(), oracle);
    System.out.printf(
        "official Iceberg Java observer emitted v1/v2 evidence at %s%n", outputRoot);
  }

  private static OracleCase createAndObserve(Path outputRoot, String name, int formatVersion)
      throws Exception {
    Path tableRoot = outputRoot.resolve(name).toAbsolutePath().normalize();
    Path dataRoot = tableRoot.resolve("data");
    java.nio.file.Files.createDirectories(dataRoot);
    LocalTableOperations operations =
        new LocalTableOperations(tableRoot, formatVersion == 1 ? 1_001L : 2_001L);
    Map<String, String> properties = new LinkedHashMap<>();
    properties.put(TableProperties.FORMAT_VERSION, Integer.toString(formatVersion));
    properties.put(TableProperties.MANIFEST_LISTS_ENABLED, "true");
    properties.put(TableProperties.MANIFEST_MERGE_ENABLED, "false");
    TableMetadata initial =
        TableMetadata.newTableMetadata(
            SCHEMA,
            PartitionSpec.unpartitioned(),
            SortOrder.unsorted(),
            tableRoot.toString(),
            properties);
    String tableUuid =
        formatVersion == 1
            ? "11111111-1111-4111-8111-111111111111"
            : "22222222-2222-4222-8222-222222222222";
    operations.commit(null, TableMetadata.buildFrom(initial).assignUUID(tableUuid).build());
    Table writerTable = new BaseTable(operations, "prisena_java_" + name);

    Path dataPath = dataRoot.resolve("rows.parquet");
    DataWriter<Record> dataWriter =
        Parquet.writeData(org.apache.iceberg.Files.localOutput(dataPath.toFile()))
            .forTable(writerTable)
            .createWriterFunc(GenericParquetWriter::buildWriter)
            .overwrite()
            .build();
    try (dataWriter) {
      GenericRecord template = GenericRecord.create(SCHEMA);
      for (OracleRow row : SOURCE_ROWS) {
        dataWriter.write(
            template.copy(Map.of("id", Long.parseLong(row.id()), "region", row.region())));
      }
    }
    writerTable.newAppend().appendFile(dataWriter.toDataFile()).commit();

    if (formatVersion == 2) {
      addV2Deletes(writerTable, dataRoot, dataPath);
    }

    String metadataLocation = operations.current().metadataFileLocation();
    Table observedTable =
        new BaseTable(
            new StaticTableOperations(metadataLocation, new LocalFileIO()),
            "prisena_java_static_" + name);
    Snapshot snapshot = observedTable.currentSnapshot();
    if (snapshot == null) {
      throw new IllegalStateException(name + " has no current Snapshot");
    }
    long snapshotId = snapshot.snapshotId();
    int schemaId = SnapshotUtil.schemaFor(observedTable, snapshotId).schemaId();
    ScanInventory inventory = scanInventory(observedTable, snapshotId);
    List<OracleRow> rows = readRows(observedTable, snapshotId);

    List<OracleRow> expectedRows =
        formatVersion == 1
            ? SOURCE_ROWS
            : List.of(new OracleRow("1", "east"), new OracleRow("4", "west"));
    if (!rows.equals(expectedRows)) {
      throw new IllegalStateException(
          name + " official reader rows differ from literal fixture contract: " + rows);
    }
    if (inventory.plannedDataFiles() != 1) {
      throw new IllegalStateException(name + " must plan exactly one data file: " + inventory);
    }
    if (formatVersion == 1
        && (inventory.plannedDeleteFiles() != 0
            || inventory.plannedPositionDeletes() != 0
            || inventory.plannedEqualityDeletes() != 0)) {
      throw new IllegalStateException("v1 must have no delete-file plan: " + inventory);
    }
    if (formatVersion == 2
        && (inventory.plannedDeleteFiles() != 2
            || inventory.plannedPositionDeletes() != 1
            || inventory.plannedEqualityDeletes() != 1)) {
      throw new IllegalStateException(
          "v2 must plan one position and one equality delete: " + inventory);
    }

    Path metadataPath = Path.of(metadataLocation).toAbsolutePath().normalize();
    return new OracleCase(
        name,
        formatVersion,
        unixRelative(outputRoot, tableRoot),
        unixRelative(outputRoot, metadataPath),
        sha256(metadataPath),
        observedTable.uuid().toString(),
        Long.toString(snapshotId),
        schemaId,
        inventory.plannedDataFiles(),
        inventory.plannedDeleteFiles(),
        inventory.plannedPositionDeletes(),
        inventory.plannedEqualityDeletes(),
        rows);
  }

  private static void addV2Deletes(Table table, Path dataRoot, Path dataPath) throws IOException {
    Path equalityPath = dataRoot.resolve("equality-delete-id-3.parquet");
    Schema equalitySchema = table.schema().select("id");
    EqualityDeleteWriter<Record> equalityWriter =
        Parquet.writeDeletes(org.apache.iceberg.Files.localOutput(equalityPath.toFile()))
            .forTable(table)
            .rowSchema(equalitySchema)
            .equalityFieldIds(1)
            .createWriterFunc(GenericParquetWriter::buildWriter)
            .overwrite()
            .buildEqualityWriter();
    try (equalityWriter) {
      equalityWriter.write(GenericRecord.create(equalitySchema).copy(Map.of("id", 3L)));
    }
    DeleteFile equalityDelete = equalityWriter.toDeleteFile();

    Path positionPath = dataRoot.resolve("position-delete-row-1.parquet");
    PositionDeleteWriter<Record> positionWriter =
        Parquet.writeDeletes(org.apache.iceberg.Files.localOutput(positionPath.toFile()))
            .forTable(table)
            .createWriterFunc(GenericParquetWriter::buildWriter)
            .overwrite()
            .buildPositionWriter();
    try (positionWriter) {
      Record deletedRow =
          GenericRecord.create(table.schema()).copy(Map.of("id", 2L, "region", "east"));
      positionWriter.write(
          PositionDelete.<Record>create().set(dataPath.toString(), 1L, deletedRow));
    }
    DeleteFile positionDelete = positionWriter.toDeleteFile();

    table.newRowDelta().addDeletes(equalityDelete).addDeletes(positionDelete).commit();
  }

  private static ScanInventory scanInventory(Table table, long snapshotId) throws IOException {
    long dataFiles = 0;
    long deleteFiles = 0;
    long positionDeletes = 0;
    long equalityDeletes = 0;
    try (CloseableIterable<FileScanTask> tasks =
        table.newScan().useSnapshot(snapshotId).planFiles()) {
      for (FileScanTask task : tasks) {
        dataFiles += 1;
        for (DeleteFile delete : task.deletes()) {
          deleteFiles += 1;
          if (delete.content() == FileContent.POSITION_DELETES) {
            positionDeletes += 1;
          } else if (delete.content() == FileContent.EQUALITY_DELETES) {
            equalityDeletes += 1;
          } else {
            throw new IllegalStateException("unexpected delete content: " + delete.content());
          }
        }
      }
    }
    return new ScanInventory(dataFiles, deleteFiles, positionDeletes, equalityDeletes);
  }

  private static List<OracleRow> readRows(Table table, long snapshotId) throws IOException {
    List<OracleRow> rows = new ArrayList<>();
    try (CloseableIterable<Record> records =
        IcebergGenerics.read(table).useSnapshot(snapshotId).build()) {
      for (Record record : records) {
        rows.add(
            new OracleRow(
                Long.toString((Long) record.getField("id")),
                record.getField("region").toString()));
      }
    }
    rows.sort(Comparator.comparingLong(row -> Long.parseLong(row.id())));
    return List.copyOf(rows);
  }

  private static String unixRelative(Path root, Path path) {
    return root.relativize(path).toString().replace(java.io.File.separatorChar, '/');
  }

  private static String sha256(Path path) throws IOException, NoSuchAlgorithmException {
    byte[] digest =
        MessageDigest.getInstance("SHA-256").digest(java.nio.file.Files.readAllBytes(path));
    StringBuilder hex = new StringBuilder(digest.length * 2);
    for (byte value : digest) {
      hex.append(String.format("%02x", value & 0xff));
    }
    return hex.toString();
  }

  public record Oracle(
      String observerImplementation, String observerVersion, List<OracleCase> cases) {}

  public record OracleCase(
      String name,
      int formatVersion,
      String tableRoot,
      String metadataJson,
      String metadataSha256,
      String tableUuid,
      String snapshotId,
      int schemaId,
      long plannedDataFiles,
      long plannedDeleteFiles,
      long plannedPositionDeletes,
      long plannedEqualityDeletes,
      List<OracleRow> rows) {}

  public record OracleRow(String id, String region) {}

  private record ScanInventory(
      long plannedDataFiles,
      long plannedDeleteFiles,
      long plannedPositionDeletes,
      long plannedEqualityDeletes) {}

  /** Minimal local-only FileIO used by the official Java reader and writer. */
  private static final class LocalFileIO implements FileIO, Serializable {
    private static final long serialVersionUID = 1L;

    @Override
    public InputFile newInputFile(String location) {
      return org.apache.iceberg.Files.localInput(location);
    }

    @Override
    public OutputFile newOutputFile(String location) {
      return org.apache.iceberg.Files.localOutput(location);
    }

    @Override
    public void deleteFile(String location) {
      try {
        java.nio.file.Files.delete(Path.of(location));
      } catch (IOException error) {
        throw new RuntimeException("failed to delete local test file " + location, error);
      }
    }
  }

  /**
   * Small mutable commit surface used only to ask official snapshot writers to
   * produce spec-valid metadata and manifests. The observer later discards it
   * and reopens one explicit metadata JSON with StaticTableOperations.
   */
  private static final class LocalTableOperations implements TableOperations {
    private final Path root;
    private final LocalFileIO io = new LocalFileIO();
    private final AtomicLong nextSnapshotId;
    private TableMetadata current;
    private int metadataVersion;

    private LocalTableOperations(Path root, long firstSnapshotId) throws IOException {
      this.root = root;
      this.nextSnapshotId = new AtomicLong(firstSnapshotId);
      java.nio.file.Files.createDirectories(root.resolve("metadata"));
    }

    @Override
    public TableMetadata current() {
      return current;
    }

    @Override
    public TableMetadata refresh() {
      return current;
    }

    @Override
    public void commit(TableMetadata base, TableMetadata metadata) {
      if (base != current) {
        throw new CommitFailedException("independent observer commit base is stale");
      }
      String metadataLocation =
          metadataFileLocation(String.format("v%05d.metadata.json", metadataVersion));
      // The official parser attaches the physical metadata location when it
      // reads the just-written file. Setting that location on an object which
      // still carries commit changes is intentionally rejected by Iceberg.
      TableMetadataParser.write(metadata, io.newOutputFile(metadataLocation));
      current = TableMetadataParser.read(io, metadataLocation);
      metadataVersion += 1;
    }

    @Override
    public FileIO io() {
      return io;
    }

    @Override
    public String metadataFileLocation(String fileName) {
      return root.resolve("metadata").resolve(fileName).toString();
    }

    @Override
    public LocationProvider locationProvider() {
      if (current == null) {
        throw new IllegalStateException("table metadata has not been initialized");
      }
      return LocationProviders.locationsFor(current.location(), current.properties());
    }

    @Override
    public long newSnapshotId() {
      return nextSnapshotId.getAndIncrement();
    }
  }
}
