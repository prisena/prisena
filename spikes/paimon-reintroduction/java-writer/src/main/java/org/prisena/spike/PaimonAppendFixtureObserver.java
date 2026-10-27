package org.prisena.spike;

import org.apache.paimon.CoreOptions;
import org.apache.paimon.Snapshot;
import org.apache.paimon.catalog.Catalog;
import org.apache.paimon.catalog.CatalogContext;
import org.apache.paimon.catalog.CatalogFactory;
import org.apache.paimon.catalog.Identifier;
import org.apache.paimon.data.BinaryRow;
import org.apache.paimon.data.BinaryString;
import org.apache.paimon.data.GenericRow;
import org.apache.paimon.data.InternalRow;
import org.apache.paimon.disk.IOManager;
import org.apache.paimon.disk.IOManagerImpl;
import org.apache.paimon.format.parquet.ParquetInputFile;
import org.apache.paimon.fs.FileIO;
import org.apache.paimon.io.DataFileMeta;
import org.apache.paimon.manifest.FileEntry;
import org.apache.paimon.manifest.ManifestEntry;
import org.apache.paimon.manifest.ManifestFileMeta;
import org.apache.paimon.reader.RecordReader;
import org.apache.paimon.schema.Schema;
import org.apache.paimon.shade.jackson2.com.fasterxml.jackson.databind.JsonNode;
import org.apache.paimon.shade.org.apache.parquet.ParquetReadOptions;
import org.apache.paimon.shade.org.apache.parquet.hadoop.ParquetFileReader;
import org.apache.paimon.shade.org.apache.parquet.hadoop.metadata.BlockMetaData;
import org.apache.paimon.shade.org.apache.parquet.hadoop.metadata.ColumnChunkMetaData;
import org.apache.paimon.shade.org.apache.parquet.schema.Type;
import org.apache.paimon.table.FileStoreTable;
import org.apache.paimon.table.sink.BatchTableCommit;
import org.apache.paimon.table.sink.BatchTableWrite;
import org.apache.paimon.table.sink.BatchWriteBuilder;
import org.apache.paimon.table.source.DataSplit;
import org.apache.paimon.table.source.ReadBuilder;
import org.apache.paimon.table.source.Split;
import org.apache.paimon.table.source.TableScan;
import org.apache.paimon.types.DataField;
import org.apache.paimon.types.DataTypes;
import org.apache.paimon.types.RowType;
import org.apache.paimon.utils.JsonSerdeUtil;
import org.apache.paimon.utils.SerializationUtils;

import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.stream.Stream;

/** Disposable official Java writer + literal row/footer oracle; outside the application. */
public final class PaimonAppendFixtureObserver {
    private static final String COMMIT = "3a5ffe7870697e2c2605e63413fb5ac5800aae7e";
    private static final String RUNTIME_PROVENANCE_SHA =
            "8612b72a722574bf53d925e2e041efc375eb06df883b928c0ff5d151268f2cd8";
    private static final List<String> TABLES = List.of("empty", "empty_commit_attempt", "append", "partitioned");

    private static Map<String, Object> map(Object... pairs) {
        Map<String, Object> out = new LinkedHashMap<>();
        for (int i = 0; i < pairs.length; i += 2) out.put((String) pairs[i], pairs[i + 1]);
        return out;
    }

    private static String sha(InputStream in) throws Exception {
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        byte[] buffer = new byte[8192];
        for (int n; (n = in.read(buffer)) >= 0;) digest.update(buffer, 0, n);
        return HexFormat.of().formatHex(digest.digest());
    }

    private static String sha(Path path) throws Exception {
        try (InputStream in = Files.newInputStream(path)) { return sha(in); }
    }

    private static String classSha(Class<?> type) throws Exception {
        try (InputStream in = type.getResourceAsStream("/" + type.getName().replace('.', '/') + ".class")) {
            if (in == null) throw new IllegalStateException("missing loaded class resource");
            return sha(in);
        }
    }

    private static String hex(byte[] bytes) {
        return bytes == null ? null : HexFormat.of().formatHex(bytes);
    }

    private static String wire(BinaryRow row) {
        return hex(SerializationUtils.serializeBinaryRow(row));
    }

    private static String json(Object value) { return JsonSerdeUtil.toJson(value); }

    private static void writeJson(Path path, Object value) throws Exception {
        Files.writeString(path, json(value) + "\n", StandardCharsets.UTF_8,
                StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE, LinkOption.NOFOLLOW_LINKS);
    }

    private static List<Map<String, Object>> runtime(Path provenance) throws Exception {
        if (!Files.isRegularFile(provenance, LinkOption.NOFOLLOW_LINKS)
                || !sha(provenance).equals(RUNTIME_PROVENANCE_SHA)) {
            throw new IllegalArgumentException("expected immutable current-writer runtime provenance");
        }
        JsonNode root = JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(Files.readAllBytes(provenance));
        Map<String, JsonNode> expected = new LinkedHashMap<>();
        for (JsonNode item : root.required("writerRuntime").required("runtimeArtifacts")) {
            if (expected.put(item.required("file").asText(), item) != null) {
                throw new IllegalStateException("duplicate runtime artifact declaration");
            }
        }
        List<Map<String, Object>> jars = new ArrayList<>();
        Set<String> seen = new TreeSet<>();
        Path ownClasses = Path.of(PaimonAppendFixtureObserver.class.getProtectionDomain()
                .getCodeSource().getLocation().toURI()).toRealPath();
        int classDirectories = 0;
        for (String entry : System.getProperty("java.class.path").split(java.io.File.pathSeparator)) {
            Path path = Path.of(entry);
            if (Files.isDirectory(path, LinkOption.NOFOLLOW_LINKS)) {
                if (!path.toRealPath().equals(ownClasses) || ++classDirectories != 1) {
                    throw new IllegalStateException("unexpected class directory");
                }
                continue;
            }
            String name = path.getFileName().toString();
            JsonNode literal = expected.get(name);
            if (literal == null || !seen.add(name) || !Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)
                    || Files.size(path) != literal.required("bytes").asLong()
                    || !sha(path).equals(literal.required("sha256").asText())) {
                throw new IllegalStateException("runtime artifact graph differs: " + name);
            }
            jars.add(map("file", name, "bytes", Files.size(path), "sha256", sha(path)));
        }
        if (classDirectories != 1 || seen.size() != 9 || !seen.equals(expected.keySet())) {
            throw new IllegalStateException("expected exactly the pinned nine-jar runtime");
        }
        return jars;
    }

    private static List<DataField> requestedFields(boolean partitioned) {
        List<DataField> result = new ArrayList<>();
        result.add(DataTypes.FIELD(7, "id", DataTypes.INT()));
        if (partitioned) result.add(DataTypes.FIELD(40, "p/name", DataTypes.STRING()));
        result.add(DataTypes.FIELD(5, "flag", DataTypes.BOOLEAN()));
        result.add(DataTypes.FIELD(31, "big", DataTypes.BIGINT()));
        result.add(DataTypes.FIELD(2, "text", DataTypes.STRING()));
        return result;
    }

    private static List<Map<String, Object>> fields(List<DataField> fields) {
        List<Map<String, Object>> result = new ArrayList<>();
        for (DataField field : fields) result.add(map("id", field.id(), "name", field.name(),
                "type", field.type().asSQLString(), "kind", field.type().getTypeRoot().name(),
                "nullable", field.type().isNullable()));
        return result;
    }

    private static FileStoreTable create(Catalog catalog, String name, boolean partitioned) throws Exception {
        Map<String, String> options = new LinkedHashMap<>();
        options.put("file.format", "parquet");
        options.put("file.compression", "uncompressed");
        options.put("write-only", "true");
        Schema schema = new Schema(requestedFields(partitioned),
                partitioned ? List.of("p/name") : List.of(), List.of(), options, null);
        Identifier id = Identifier.create("fixture", name);
        catalog.createTable(id, schema, false);
        FileStoreTable table = (FileStoreTable) catalog.getTable(id);
        if (table.schema().id() != 0 || !table.schema().primaryKeys().isEmpty()) {
            throw new IllegalStateException("new append fixture must have Schema 0 and no primary key");
        }
        return table;
    }

    private static List<Object> row(Object... cells) { return Arrays.asList(cells); }

    private static List<List<List<Object>>> commits(boolean partitioned) {
        if (partitioned) return List.of(List.of(
                row(1, null, true, Long.MIN_VALUE, "default-null"),
                row(2, "x/y%:", false, Long.MAX_VALUE, "escaped"),
                row(2, "x/y%:", false, Long.MAX_VALUE, "escaped")), List.of(
                row(1, null, true, Long.MIN_VALUE, "default-null"),
                row(3, null, null, null, " \t"),
                row(Integer.MAX_VALUE, "x/y%:", true, 9007199254740993L, "\u00a0中🚀")));
        return List.of(List.of(
                row(Integer.MIN_VALUE, true, Long.MIN_VALUE, ""),
                row(0, false, 0L, "a"), row(null, null, null, null),
                row(7, true, 9007199254740993L, "abcdefg"),
                row(8, false, Long.MAX_VALUE, "abcdefgh"),
                row(7, true, 9007199254740993L, "abcdefg")), List.of(
                row(7, true, 9007199254740993L, "abcdefg"),
                row(Integer.MAX_VALUE, false, Long.MAX_VALUE, "中🚀"),
                row(null, true, Long.MIN_VALUE, " \t"),
                row(9, null, null, "\u00a0"), row(0, false, 0L, "a")));
    }

    private static GenericRow internal(RowType type, List<Object> cells) {
        if (type.getFieldCount() != cells.size()) throw new IllegalArgumentException("literal row arity differs");
        GenericRow row = new GenericRow(cells.size());
        for (int i = 0; i < cells.size(); i++) {
            Object cell = cells.get(i);
            if (cell != null) cell = switch (type.getTypeAt(i).getTypeRoot()) {
                case VARCHAR -> BinaryString.fromString((String) cell);
                case INTEGER -> ((Number) cell).intValue();
                case BIGINT -> ((Number) cell).longValue();
                case BOOLEAN -> (Boolean) cell;
                default -> throw new IllegalStateException("literal type outside helper profile");
            };
            row.setField(i, cell);
        }
        return row;
    }

    private static int batch(FileStoreTable table, Path scratch, List<List<Object>> rows) throws Exception {
        Files.createDirectory(scratch);
        BatchWriteBuilder builder = table.newBatchWriteBuilder();
        try (IOManager io = new IOManagerImpl(scratch.toString());
                BatchTableWrite write = builder.newWrite().withIOManager(io);
                BatchTableCommit commit = builder.newCommit()) {
            for (List<Object> row : rows) write.write(internal(table.rowType(), row));
            var messages = write.prepareCommit();
            int count = messages.size();
            commit.commit(messages);
            return count;
        }
    }

    private static Map<String, Object> identity(BinaryRow partition, int bucket, DataFileMeta file) {
        return map("partitionHex", wire(partition), "bucket", bucket, "level", file.level(),
                "fileName", file.fileName(), "extraFiles", file.extraFiles(),
                "embeddedIndexHex", hex(file.embeddedIndex()), "externalPath", file.externalPath().orElse(null));
    }

    private static Map<String, Object> file(BinaryRow partition, int bucket, DataFileMeta file) {
        if (bucket < 0 || !file.extraFiles().isEmpty() || file.embeddedIndex() != null
                || file.externalPath().isPresent() || file.deleteRowCount().orElse(0L) != 0
                || file.firstRowId() != null || file.writeCols() != null) {
            throw new IllegalStateException("unexpected physical feature outside ordinary append fixture");
        }
        return map("identity", identity(partition, bucket, file), "schemaId", file.schemaId(),
                "partitionMemoryHex", hex(partition.toBytes()), "fileSize", file.fileSize(),
                "physicalRowCount", file.rowCount(), "fileFormat", file.fileFormat(),
                "deleteRowCount", file.deleteRowCount().orElse(null), "firstRowId", file.firstRowId(),
                "writeCols", file.writeCols(), "writeColsSequences", file.writeColsSequences());
    }

    private static List<Object> readRow(InternalRow row, RowType type) {
        List<Object> result = new ArrayList<>();
        for (int i = 0; i < type.getFieldCount(); i++) {
            if (row.isNullAt(i)) { result.add(null); continue; }
            result.add(switch (type.getTypeAt(i).getTypeRoot()) {
                case VARCHAR -> row.getString(i).toString();
                case INTEGER -> row.getInt(i);
                case BIGINT -> row.getLong(i);
                case BOOLEAN -> row.getBoolean(i);
                default -> throw new IllegalStateException("reader type outside helper profile");
            });
        }
        return result;
    }

    private static Map<String, Object> parquet(Path local) throws Exception {
        // Keep literal '%' characters from Paimon's partition escaping. Passing
        // a Java URI string here would quote them a second time in this API.
        org.apache.paimon.fs.Path path = new org.apache.paimon.fs.Path(local.toString());
        // This pinned Paimon reader requires its own ParquetInputFile; a shaded
        // HadoopInputFile is not an interchangeable implementation in this bundle.
        try (FileIO io = FileIO.get(path, CatalogContext.create(path));
                ParquetFileReader reader = new ParquetFileReader(
                        ParquetInputFile.fromPath(io, path, Files.size(local)), ParquetReadOptions.builder().build(), null)) {
            List<Map<String, Object>> columns = new ArrayList<>();
            for (Type type : reader.getFileMetaData().getSchema().getFields()) {
                if (!type.isPrimitive()) throw new IllegalStateException("fixture Parquet must be flat");
                columns.add(map("name", type.getName(), "fieldId", type.getId() == null ? null : type.getId().intValue(),
                        "repetition", type.getRepetition().name(),
                        "physicalType", type.asPrimitiveType().getPrimitiveTypeName().name(),
                        "logicalType", type.getLogicalTypeAnnotation() == null ? null : type.getLogicalTypeAnnotation().toString(),
                        "originalType", type.getOriginalType() == null ? null : type.getOriginalType().name()));
            }
            List<Map<String, Object>> groups = new ArrayList<>();
            for (BlockMetaData group : reader.getRowGroups()) {
                List<Map<String, Object>> chunks = new ArrayList<>();
                for (ColumnChunkMetaData chunk : group.getColumns()) {
                    if (!chunk.getCodec().name().equals("UNCOMPRESSED")) {
                        throw new IllegalStateException("fixture codec must be actual UNCOMPRESSED");
                    }
                    chunks.add(map("path", chunk.getPath().toDotString(), "codec", chunk.getCodec().name(),
                            "physicalType", chunk.getType().name(), "valueCount", chunk.getValueCount(),
                            "compressedBytes", chunk.getTotalSize(), "uncompressedBytes", chunk.getTotalUncompressedSize()));
                }
                groups.add(map("rowCount", group.getRowCount(), "columns", chunks));
            }
            return map("schemaText", reader.getFileMetaData().getSchema().toString(), "fields", columns,
                    "rowCount", reader.getRecordCount(), "rowGroups", groups,
                    "createdBy", reader.getFileMetaData().getCreatedBy());
        }
    }

    private static List<List<Object>> sorted(List<List<Object>> rows) {
        List<List<Object>> result = new ArrayList<>(rows);
        result.sort(Comparator.comparing(PaimonAppendFixtureObserver::json));
        return result;
    }

    private static Map<String, Object> observe(FileStoreTable original, Path tableRoot,
                                               String name, List<List<Object>> literal) throws Exception {
        Long latest = original.snapshotManager().latestSnapshotIdFromFileSystem();
        FileStoreTable table = latest == null ? original : original.copy(Map.of("scan.snapshot-id", latest.toString()));
        Snapshot snapshot = latest == null ? null : table.snapshot(latest);
        if (snapshot != null && (snapshot.schemaId() != 0 || snapshot.indexManifest() != null
                || snapshot.changelogManifestList() != null)) {
            throw new IllegalStateException("fixture unexpectedly acquired schema evolution/index/changelog");
        }
        ReadBuilder builder = table.newReadBuilder();
        TableScan.Plan plan = builder.newScan().plan();
        List<List<Object>> actual = new ArrayList<>();
        try (RecordReader<InternalRow> reader = builder.newRead().executeFilter().createReader(plan)) {
            reader.forEachRemaining(row -> actual.add(readRow(row, builder.readType())));
        }
        List<List<Object>> expected = sorted(literal), observed = sorted(actual);
        if (!JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.valueToTree(expected)
                .equals(JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.valueToTree(observed))) {
            throw new AssertionError("official batch rows differ from independent literal rows: " + name);
        }
        List<Map<String, Object>> active = new ArrayList<>(), manifests = new ArrayList<>();
        if (snapshot != null) {
            List<ManifestEntry> entries = new ArrayList<>();
            for (String role : List.of("base", "delta")) {
                String list = role.equals("base") ? snapshot.baseManifestList() : snapshot.deltaManifestList();
                for (ManifestFileMeta meta : table.manifestListReader().read(list)) {
                    List<ManifestEntry> records = table.manifestFileReader().read(meta.fileName());
                    manifests.add(map("role", role, "manifestList", list, "fileName", meta.fileName(),
                            "fileSize", meta.fileSize(), "declaredAdds", meta.numAddedFiles(),
                            "declaredDeletes", meta.numDeletedFiles(), "recordCount", records.size()));
                    for (ManifestEntry entry : records) {
                        if (!entry.kind().name().equals("ADD")) throw new IllegalStateException("ordinary append fixture contains DELETE");
                    }
                    entries.addAll(records);
                }
            }
            for (ManifestEntry entry : FileEntry.mergeEntries(entries)) {
                active.add(file(entry.partition(), entry.bucket(), entry.file()));
            }
            active.sort(Comparator.comparing(item -> json(item.get("identity"))));
        }
        List<Map<String, Object>> splits = new ArrayList<>();
        Set<String> plannedIdentities = new TreeSet<>(), metadataIdentities = new TreeSet<>();
        for (Map<String, Object> item : active) metadataIdentities.add(json(item.get("identity")));
        for (Split split : plan.splits()) {
            if (!(split instanceof DataSplit data) || latest == null || data.snapshotId() != latest
                    || data.deletionFiles().isPresent()) throw new IllegalStateException("unexpected official batch split");
            var bucketUri = new org.apache.paimon.fs.Path(data.bucketPath()).toUri();
            Path bucket = (bucketUri.getScheme() == null ? Path.of(data.bucketPath()) : Path.of(bucketUri)).toRealPath();
            if (!bucket.startsWith(tableRoot)) throw new IllegalStateException("official bucket path escaped disposable table");
            List<Map<String, Object>> files = new ArrayList<>();
            for (DataFileMeta meta : data.dataFiles()) {
                Map<String, Object> item = file(data.partition(), data.bucket(), meta);
                Path local = bucket.resolve(meta.fileName());
                if (!Files.isRegularFile(local, LinkOption.NOFOLLOW_LINKS) || !local.toRealPath().startsWith(tableRoot)
                        || Files.size(local) != meta.fileSize()) throw new IllegalStateException("actual data file differs");
                item.put("relativePath", tableRoot.relativize(local).toString());
                item.put("sha256", sha(local));
                Map<String, Object> physical = parquet(local);
                if (!physical.get("rowCount").equals(meta.rowCount())) throw new IllegalStateException("footer/manifest row counts differ");
                item.put("parquet", physical);
                files.add(item); plannedIdentities.add(json(item.get("identity")));
            }
            splits.add(map("snapshotId", data.snapshotId(), "partitionHex", wire(data.partition()),
                    "partitionMemoryHex", hex(data.partition().toBytes()), "bucket", data.bucket(),
                    "relativeBucketPath", tableRoot.relativize(bucket).toString(), "totalBuckets", data.totalBuckets(),
                    "physicalRowCount", data.rowCount(), "dataFiles", files));
        }
        if (!plannedIdentities.equals(metadataIdentities)) {
            throw new AssertionError("this finite append fixture's official plan and official metadata inventories differ");
        }
        return map("table", name, "snapshotId", latest, "schemaId", table.schema().id(),
                "logicalFieldOrder", table.schema().fieldNames(), "expectedRows", expected,
                "officialBatchRows", observed, "literalRowsPassed", true, "rowCount", observed.size(),
                "manifestOccurrences", manifests, "officialMetadataActiveFiles", active,
                "officialBatchDataSplits", splits, "finiteMetadataAndBatchIdentitySetsEqual", true);
    }

    private static List<Map<String, Object>> inventory(Path warehouse) throws Exception {
        List<Map<String, Object>> files = new ArrayList<>();
        for (String name : TABLES) {
            Path table = warehouse.resolve("fixture.db").resolve(name);
            try (Stream<Path> walk = Files.walk(table)) {
                for (Path path : walk.sorted().toList()) {
                    if (Files.isSymbolicLink(path)) throw new IllegalStateException("fixture contains link");
                    if (!Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) continue;
                    byte[] bytes = Files.readAllBytes(path);
                    MessageDigest blob = MessageDigest.getInstance("SHA-1");
                    blob.update(("blob " + bytes.length + "\0").getBytes(StandardCharsets.US_ASCII));
                    blob.update(bytes);
                    files.add(map("path", name + "/" + table.relativize(path), "bytes", bytes.length,
                            "sha256", sha(path), "gitBlobSha1", hex(blob.digest())));
                }
            }
        }
        if (files.size() >= 29) throw new IllegalStateException("table files plus oracle/provenance/README must remain below 32");
        return files;
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 3) throw new IllegalArgumentException("usage: source.java current-writer-PROVENANCE.json new-/tmp-output-directory");
        Path source = Path.of(args[0]).toRealPath();
        Path provenance = Path.of(args[1]).toRealPath();
        if (!Files.isRegularFile(source, LinkOption.NOFOLLOW_LINKS) || Files.size(source) > 128 * 1024) {
            throw new IllegalArgumentException("helper source must be a bounded ordinary file");
        }
        String sourceSha = sha(source);
        List<Map<String, Object>> jars = runtime(provenance);
        Path requested = Path.of(args[2]).toAbsolutePath().normalize();
        Path parent = requested.getParent().toRealPath();
        if (!parent.startsWith(Path.of("/tmp").toRealPath())) throw new IllegalArgumentException("output must be under /tmp");
        Path output = parent.resolve(requested.getFileName());
        Files.createDirectory(output); // Exclusive: no replacement, catalog outside /tmp, or in-place fixture regeneration.
        Path warehouse = output.resolve("warehouse");
        Path scratch = Files.createDirectory(output.resolve("scratch"));
        List<Map<String, Object>> schemas = new ArrayList<>(), cases = new ArrayList<>();
        Map<String, Object> emptyCommit = new LinkedHashMap<>();
        try (Catalog catalog = CatalogFactory.createCatalog(CatalogContext.create(
                new org.apache.paimon.fs.Path(warehouse.toUri().toString())))) {
            catalog.createDatabase("fixture", false);
            for (String name : TABLES) {
                boolean partitioned = name.equals("partitioned");
                FileStoreTable table = create(catalog, name, partitioned);
                Path local = warehouse.resolve("fixture.db").resolve(name).toRealPath();
                Path committedSchema = local.resolve("schema/schema-0");
                schemas.add(map("table", name, "requestedFields", fields(requestedFields(partitioned)),
                        "officialFields", fields(table.schema().fields()),
                        "committedSchemaRelativePath", "schema/schema-0", "committedSchemaSha256", sha(committedSchema),
                        // The runtime table object adds a temporary path option;
                        // the fixture's declared schema is the actual source JSON.
                        "schema", JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(Files.readAllBytes(committedSchema))));
                if (name.equals("empty")) {
                    cases.add(observe(table, local, name, List.of()));
                } else if (name.equals("empty_commit_attempt")) {
                    Long before = table.snapshotManager().latestSnapshotIdFromFileSystem();
                    int messages = batch(table, scratch.resolve(name), List.of());
                    Long after = table.snapshotManager().latestSnapshotIdFromFileSystem();
                    emptyCommit.putAll(map("beforeSnapshotId", before, "prepareCommitMessageCount", messages,
                            "afterSnapshotId", after, "createdCommittedEmptySnapshot", after != null,
                            "operation", "BatchTableWrite with zero write calls; commit(prepareCommit())"));
                    cases.add(observe(table, local, name, List.of()));
                } else {
                    List<List<Object>> cumulative = new ArrayList<>();
                    int batch = 0;
                    for (List<List<Object>> literal : commits(partitioned)) {
                        batch(table, scratch.resolve(name + "-" + ++batch), literal);
                        cumulative.addAll(literal);
                        Map<String, Object> observation = observe(table, local, name, cumulative);
                        observation.put("commitOrdinal", batch);
                        observation.put("literalCommitRows", literal);
                        cases.add(observation);
                    }
                }
            }
        }
        List<Map<String, Object>> files = inventory(warehouse);
        long bytes = files.stream().mapToLong(item -> ((Number) item.get("bytes")).longValue()).sum();
        if (!sha(source).equals(sourceSha) || !sha(provenance).equals(RUNTIME_PROVENANCE_SHA)) {
            throw new IllegalStateException("source/runtime provenance changed during generation");
        }
        Map<String, Object> classes = new LinkedHashMap<>();
        for (Class<?> type : List.of(CatalogFactory.class, Schema.class, BatchWriteBuilder.class,
                FileEntry.class, DataSplit.class, SerializationUtils.class, ParquetFileReader.class, ParquetInputFile.class)) {
            classes.put(type.getName(), classSha(type));
        }
        Map<String, Object> report = map("schemaVersion", "prisena-paimon-append-read-oracle-v1",
                "scope", "Independent official Java append writer/batch reader and shaded Parquet footer evidence only; no Rust/native/rows/PW authority",
                "status", "passed-official-append-observations", "officialRelease", map(
                        "coordinate", "org.apache.paimon:paimon-bundle:2.1.0", "referenceSourceCommit", COMMIT,
                        "sourceToJarRebuildClaim", false), "helperSourceSha256", sourceSha,
                "loadedHelperClassSha256", classSha(PaimonAppendFixtureObserver.class), "apiClassSha256", classes,
                "runtimeProvenanceSha256", RUNTIME_PROVENANCE_SHA, "runtimeJars", jars,
                "javaRuntime", map("version", System.getProperty("java.runtime.version"), "vendor", System.getProperty("java.vendor")),
                "partitionDefaults", map("defaultName", CoreOptions.PARTITION_DEFAULT_NAME.defaultValue(),
                        "legacyName", CoreOptions.PARTITION_GENERATE_LEGACY_NAME.defaultValue(),
                        "onlyValueInPath", CoreOptions.FORMAT_TABLE_PARTITION_ONLY_VALUE_IN_PATH.defaultValue()),
                "binaryRowRepresentation", "partitionHex is official SerializationUtils.serializeBinaryRow including BE arity; partitionMemoryHex is BinaryRow.toBytes",
                "metadataActiveDefinition", "Official FileEntry.mergeEntries over every selected base and delta manifest occurrence",
                "planDefinition", "Official batch DataSplit selection; equality with metadata active is asserted for these finite fixtures only",
                "literalOrder", "Full logical field order; each cumulative multiset sorted by canonical Java JSON solely for comparison, duplicates retained",
                "emptyCommitAttempt", emptyCommit, "schemas", schemas, "cases", cases,
                "tableInventory", map("fileCount", files.size(), "bytes", bytes, "files", files));
        writeJson(output.resolve("oracle.json"), report);
        System.out.println("PASS " + cases.size() + " official row selections; " + files.size() + " table files, " + bytes
                + " bytes; empty commit Snapshot=" + emptyCommit.get("afterSnapshotId")
                + "; oracle SHA256=" + sha(output.resolve("oracle.json")));
    }
}
