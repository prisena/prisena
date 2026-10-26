package org.prisena.spike;

import org.apache.paimon.CoreOptions;
import org.apache.paimon.KeyValue;
import org.apache.paimon.catalog.CatalogContext;
import org.apache.paimon.data.BinaryString;
import org.apache.paimon.data.GenericRow;
import org.apache.paimon.data.InternalRow;
import org.apache.paimon.deletionvectors.BitmapDeletionVector;
import org.apache.paimon.deletionvectors.DeletionVector;
import org.apache.paimon.deletionvectors.DeletionVectorsIndexFile;
import org.apache.paimon.format.parquet.ParquetInputFile;
import org.apache.paimon.fs.FileIO;
import org.apache.paimon.index.DeletionVectorMeta;
import org.apache.paimon.manifest.IndexManifestEntry;
import org.apache.paimon.mergetree.compact.DeduplicateMergeFunction;
import org.apache.paimon.mergetree.compact.ReducerMergeFunctionWrapper;
import org.apache.paimon.mergetree.compact.SortMergeReader;
import org.apache.paimon.mergetree.compact.SortMergeReaderWithLoserTree;
import org.apache.paimon.mergetree.compact.SortMergeReaderWithMinHeap;
import org.apache.paimon.options.Options;
import org.apache.paimon.reader.RecordReader;
import org.apache.paimon.shade.jackson2.com.fasterxml.jackson.databind.JsonNode;
import org.apache.paimon.shade.org.apache.parquet.ParquetReadOptions;
import org.apache.paimon.shade.org.apache.parquet.column.page.PageReadStore;
import org.apache.paimon.shade.org.apache.parquet.example.data.Group;
import org.apache.paimon.shade.org.apache.parquet.example.data.simple.convert.GroupRecordConverter;
import org.apache.paimon.shade.org.apache.parquet.hadoop.ParquetFileReader;
import org.apache.paimon.shade.org.apache.parquet.io.ColumnIOFactory;
import org.apache.paimon.shade.org.apache.parquet.schema.MessageType;
import org.apache.paimon.shade.org.apache.parquet.schema.Type;
import org.apache.paimon.table.FileStoreTable;
import org.apache.paimon.table.FileStoreTableFactory;
import org.apache.paimon.table.source.DeletionFile;
import org.apache.paimon.types.DataTypes;
import org.apache.paimon.types.RowKind;
import org.apache.paimon.types.RowType;
import org.apache.paimon.utils.JsonSerdeUtil;
import org.apache.paimon.utils.SerializationUtils;
import org.apache.paimon.utils.UserDefinedSeqComparator;

import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.stream.Stream;
import java.util.zip.CRC32;

/** Offline official Java reference observations only; never an application reader. */
public final class PaimonPkOracleObserver {
    private static final String COMMIT = "3a5ffe7870697e2c2605e63413fb5ac5800aae7e";
    private static final String PROVENANCE_SHA = "8612b72a722574bf53d925e2e041efc375eb06df883b928c0ff5d151268f2cd8";
    private static final String INVENTORY_SHA = "85cd760b18a076cb28d562a63da062563cb5a16a64a4f8ead99a3f8362df7c0b";
    private static final List<String> TABLES = List.of("append", "pk_mor", "pk_dv");

    private static Map<String, Object> map(Object... pairs) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (int i = 0; i < pairs.length; i += 2) result.put((String) pairs[i], pairs[i + 1]);
        return result;
    }

    private static String sha(byte[] bytes) throws Exception {
        return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));
    }

    private static byte[] bounded(Path path, int maximum) throws Exception {
        if (!Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS) || Files.size(path) > maximum) {
            throw new IllegalArgumentException("bounded ordinary input required: " + path.getFileName());
        }
        try (InputStream input = Files.newInputStream(path, LinkOption.NOFOLLOW_LINKS)) {
            byte[] bytes = input.readNBytes(maximum + 1);
            if (bytes.length > maximum) throw new IllegalStateException("input grew beyond bound");
            return bytes;
        }
    }

    private static String classSha(Class<?> type) throws Exception {
        try (InputStream input = type.getResourceAsStream("/" + type.getName().replace('.', '/') + ".class")) {
            if (input == null) throw new IllegalStateException("missing loaded API class");
            return sha(input.readAllBytes());
        }
    }

    private static JsonNode fixtureInventory(Path root) throws Exception {
        byte[] inventory = bounded(root.resolve("inventory.json"), 128 * 1024);
        byte[] provenance = bounded(root.resolve("PROVENANCE.json"), 128 * 1024);
        if (!sha(inventory).equals(INVENTORY_SHA) || !sha(provenance).equals(PROVENANCE_SHA)) {
            throw new IllegalArgumentException("expected immutable current Java fixture provenance/inventory");
        }
        JsonNode declarations = JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(inventory);
        Set<String> expected = new TreeSet<>();
        long total = 0;
        for (JsonNode item : declarations.required("files")) {
            String relative = item.required("path").asText();
            Path path = Path.of(relative);
            if (path.isAbsolute() || !path.normalize().equals(path) || path.getNameCount() < 3
                    || !TABLES.contains(path.getName(0).toString()) || !expected.add(relative)) {
                throw new IllegalStateException("noncanonical fixture inventory");
            }
            byte[] bytes = bounded(root.resolve(path), 64 * 1024);
            if (bytes.length != item.required("bytes").asInt() || !sha(bytes).equals(item.required("sha256").asText())) {
                throw new IllegalStateException("fixture bytes differ: " + relative);
            }
            total += bytes.length;
        }
        Set<String> actual = new TreeSet<>();
        for (String table : TABLES) {
            if (!Files.isDirectory(root.resolve(table), LinkOption.NOFOLLOW_LINKS)) {
                throw new IllegalStateException("fixture table directory required");
            }
            try (Stream<Path> walk = Files.walk(root.resolve(table))) {
                for (Path path : walk.toList()) {
                    if (Files.isSymbolicLink(path)) throw new IllegalStateException("fixture links refused");
                    if (Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) actual.add(root.relativize(path).toString());
                }
            }
        }
        if (!actual.equals(expected) || expected.size() != 77 || total != 88880) {
            throw new IllegalStateException("expected complete frozen 77-file/88880-byte corpus");
        }
        return declarations;
    }

    private static List<Map<String, Object>> runtime(Path root) throws Exception {
        JsonNode provenance = JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(bounded(root.resolve("PROVENANCE.json"), 128 * 1024));
        Map<String, JsonNode> expected = new LinkedHashMap<>();
        for (JsonNode artifact : provenance.required("writerRuntime").required("runtimeArtifacts")) {
            expected.put(artifact.required("file").asText(), artifact);
        }
        List<Map<String, Object>> actual = new ArrayList<>();
        Set<String> seen = new TreeSet<>();
        Path ownClasses = Path.of(PaimonPkOracleObserver.class.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
        int directories = 0;
        for (String entry : System.getProperty("java.class.path").split(java.io.File.pathSeparator)) {
            Path path = Path.of(entry);
            if (Files.isDirectory(path, LinkOption.NOFOLLOW_LINKS)) {
                if (!path.toRealPath().equals(ownClasses) || ++directories != 1) throw new IllegalStateException("unexpected class directory");
                continue;
            }
            String name = path.getFileName().toString();
            JsonNode wanted = expected.get(name);
            byte[] bytes = bounded(path, 64 * 1024 * 1024);
            if (wanted == null || !seen.add(name) || bytes.length != wanted.required("bytes").asLong()
                    || !sha(bytes).equals(wanted.required("sha256").asText())) throw new IllegalStateException("runtime artifact differs: " + name);
            actual.add(map("file", name, "bytes", bytes.length, "sha256", sha(bytes)));
        }
        if (directories != 1 || seen.size() != 9 || !seen.equals(expected.keySet())) throw new IllegalStateException("expected pinned nine-JAR runtime");
        return actual;
    }

    private static Map<String, Object> physical(Path root, Path local) throws Exception {
        byte[] before = bounded(local, 64 * 1024);
        org.apache.paimon.fs.Path path = new org.apache.paimon.fs.Path(local.toString());
        try (FileIO io = FileIO.get(path, CatalogContext.create(path));
                ParquetFileReader reader = new ParquetFileReader(ParquetInputFile.fromPath(io, path, before.length), ParquetReadOptions.builder().build(), null)) {
            MessageType schema = reader.getFileMetaData().getSchema();
            if (schema.getFieldCount() > 32 || reader.getRecordCount() > 64) throw new IllegalStateException("finite physical observation bound");
            List<Map<String, Object>> fields = new ArrayList<>();
            for (Type field : schema.getFields()) {
                if (!field.isPrimitive()) throw new IllegalStateException("flat observation required");
                fields.add(map("name", field.getName(), "id", field.getId() == null ? null : field.getId().intValue(),
                        "repetition", field.getRepetition().name(), "physical", field.asPrimitiveType().getPrimitiveTypeName().name(),
                        "logical", field.getLogicalTypeAnnotation() == null ? null : field.getLogicalTypeAnnotation().toString()));
            }
            List<Map<String, Object>> rows = new ArrayList<>();
            PageReadStore next;
            while ((next = reader.readNextRowGroup()) != null) {
                try (PageReadStore pages = next) {
                    if (pages.getRowCount() > 64 || rows.size() + pages.getRowCount() > 64) throw new IllegalStateException("finite row count bound");
                    var records = new ColumnIOFactory().getColumnIO(schema).getRecordReader(pages, new GroupRecordConverter(schema));
                    for (long n = 0; n < pages.getRowCount(); n++) {
                        Group row = records.read();
                        Map<String, Object> values = new LinkedHashMap<>();
                        for (int i = 0; i < schema.getFieldCount(); i++) {
                            Object value = null;
                            if (row.getFieldRepetitionCount(i) > 0) value = switch (schema.getType(i).asPrimitiveType().getPrimitiveTypeName()) {
                                case INT32 -> row.getInteger(i, 0);
                                case INT64 -> row.getLong(i, 0);
                                case BOOLEAN -> row.getBoolean(i, 0);
                                case BINARY -> row.getBinary(i, 0).toStringUsingUTF8();
                                default -> throw new IllegalStateException("physical observation scalar");
                            };
                            values.put(schema.getFieldName(i), value);
                        }
                        rows.add(map("physicalFileOrdinal", rows.size(), "values", values));
                    }
                }
            }
            if (!sha(before).equals(sha(bounded(local, 64 * 1024)))) throw new IllegalStateException("physical fixture changed");
            return map("path", root.relativize(local).toString(), "bytes", before.length, "sha256", sha(before),
                    "schemaText", schema.toString(), "fields", fields, "rows", rows);
        }
    }

    private record Frame(Map<String, Object> observation, List<Map<String, Object>> selections) {}

    private static List<Map<String, Object>> deletionVectors(Path root) throws Exception {
        Path tableRoot = root.resolve("pk_dv");
        org.apache.paimon.fs.Path path = new org.apache.paimon.fs.Path(tableRoot.toString());
        Map<String, Frame> frames = new LinkedHashMap<>();
        try (FileIO io = FileIO.get(path, CatalogContext.create(path))) {
            FileStoreTable table = FileStoreTableFactory.create(io, path);
            // Literal reference selections, not descriptors mirrored from METADATA_ORACLE.json.
            for (long snapshotId : List.of(2L, 4L, 6L, 8L)) {
                var snapshot = table.snapshot(snapshotId);
                if (snapshot.indexManifest() == null) continue;
                for (IndexManifestEntry entry : table.indexManifestFileReader().read(snapshot.indexManifest())) {
                    var index = entry.indexFile();
                    if (!entry.kind().name().equals("ADD") || !index.indexType().equals("DELETION_VECTORS")
                            || index.dvRanges() == null || index.dvRanges().size() > 8 || index.externalPath() != null) {
                        throw new IllegalStateException("unexpected finite index declaration");
                    }
                    String relative = "pk_dv/index/" + index.fileName();
                    Path local = root.resolve(relative);
                    byte[] bytes = bounded(local, 64 * 1024);
                    if (bytes.length != index.fileSize() || bytes[0] != DeletionVectorsIndexFile.VERSION_ID_V1) throw new IllegalStateException("DV bound/version");
                    for (DeletionVectorMeta range : index.dvRanges().values()) {
                        String key = relative + ":" + range.offset() + ":" + range.length() + ":" + range.dataFileName();
                        Map<String, Object> selection = map("snapshotId", snapshotId, "indexManifest", snapshot.indexManifest(),
                                "kind", entry.kind().name(), "partitionHex", HexFormat.of().formatHex(SerializationUtils.serializeBinaryRow(entry.partition())),
                                "bucket", entry.bucket(), "declaredIndexRows", index.rowCount());
                        Frame existing = frames.get(key);
                        if (existing != null) { existing.selections().add(selection); continue; }
                        DeletionVector vector = DeletionVector.read(io, new DeletionFile(local.toString(), range.offset(), range.length(), range.cardinality()));
                        if (!(vector instanceof BitmapDeletionVector) || vector.getCardinality() > 64
                                || range.cardinality() == null || vector.getCardinality() != range.cardinality()) throw new IllegalStateException("finite Bitmap32 cardinality");
                        List<Long> positions = new ArrayList<>((int) vector.getCardinality());
                        vector.forEachDeletedPosition(positions::add);
                        int start = range.offset();
                        int bitmapLength = ByteBuffer.wrap(bytes, start, 4).getInt();
                        int end = Math.addExact(start, Math.addExact(bitmapLength, 8));
                        if (start < 1 || bitmapLength != range.length() || end > bytes.length) throw new IllegalStateException("actual Bitmap32 stored span");
                        CRC32 crc = new CRC32(); crc.update(bytes, start + 4, bitmapLength);
                        long storedCrc = Integer.toUnsignedLong(ByteBuffer.wrap(bytes, start + 4 + bitmapLength, 4).getInt());
                        if (storedCrc != crc.getValue()) throw new IllegalStateException("independent CRC32 differs");
                        List<Map<String, Object>> selections = new ArrayList<>(); selections.add(selection);
                        frames.put(key, new Frame(map("path", relative, "bytes", bytes.length, "sha256", sha(bytes), "version", (int) bytes[0],
                                "originalIndexFileHex", HexFormat.of().formatHex(bytes), "originalStoredFrameHex", HexFormat.of().formatHex(Arrays.copyOfRange(bytes, start, end)),
                                "dataFileName", range.dataFileName(), "offset", start, "declaredLength", range.length(),
                                "declaredCardinality", range.cardinality(), "fullStoredSpanStart", start, "fullStoredSpanEndExclusive", end,
                                "fullStoredSpanBytes", bitmapLength + 8, "crc32StoredUnsigned", storedCrc, "crc32ObservedUnsigned", crc.getValue(),
                                "officialClass", vector.getClass().getName(), "officialDeletedPhysicalFileOrdinals", positions, "sourceSelections", selections), selections));
                    }
                }
            }
        }
        if (frames.size() != 2) throw new IllegalStateException("expected exactly two actual frozen Bitmap32 frames");
        return frames.values().stream().map(Frame::observation).toList();
    }

    private static KeyValue kv(long sequence, RowKind kind, String payload, long sourceSequence, int level) {
        return new KeyValue().replace(GenericRow.of(1), sequence, kind,
                GenericRow.of(BinaryString.fromString(payload), sourceSequence)).setLevel(level);
    }

    private static Map<String, Object> value(KeyValue value) {
        return map("key", List.of(value.key().getInt(0)), "sequence", value.sequenceNumber(), "kind", value.valueKind().name(),
                "kindByte", value.valueKind().toByteValue(), "add", value.isAdd(), "payload", value.value().getString(0).toString(),
                "sourceSequence", value.value().getLong(1), "level", value.level());
    }

    private static RecordReader<KeyValue> one(KeyValue value) {
        return new RecordReader<>() {
            boolean done;
            public RecordIterator<KeyValue> readBatch() {
                if (done) return null;
                done = true;
                return new RecordIterator<>() {
                    boolean emitted;
                    public KeyValue next() { if (emitted) return null; emitted = true; return value; }
                    public void releaseBatch() {}
                };
            }
            public void close() {}
        };
    }

    private static Map<String, Object> sortCase(String label, KeyValue a, KeyValue b, boolean reverse,
            boolean ignoreDelete, Boolean ascending, CoreOptions.SortEngine engine) throws Exception {
        List<KeyValue> actualOrder = reverse ? List.of(b, a) : List.of(a, b);
        List<Map<String, Object>> inputs = actualOrder.stream().map(PaimonPkOracleObserver::value).toList();
        List<RecordReader<KeyValue>> readers = actualOrder.stream().map(PaimonPkOracleObserver::one).toList();
        RowType values = RowType.of(DataTypes.FIELD(0, "payload", DataTypes.STRING()), DataTypes.FIELD(1, "version", DataTypes.BIGINT()));
        var comparator = ascending == null ? null : UserDefinedSeqComparator.create(values, List.of("version"), ascending);
        Options options = new Options(); options.set(CoreOptions.IGNORE_DELETE, ignoreDelete);
        try (var reader = SortMergeReader.createSortMergeReader(readers,
                (InternalRow x, InternalRow y) -> Integer.compare(x.getInt(0), y.getInt(0)), comparator,
                new ReducerMergeFunctionWrapper(DeduplicateMergeFunction.factory(options).create(values)), engine)) {
            List<Map<String, Object>> output = new ArrayList<>();
            reader.forEachRemaining(result -> output.add(value(result)));
            if (output.size() != 1) throw new IllegalStateException("finite reference group must produce one pre-drop result");
            boolean unequalPayload = !a.value().getString(0).equals(b.value().getString(0))
                    || a.value().getLong(1) != b.value().getLong(1);
            boolean ambiguous = a.key().getInt(0) == b.key().getInt(0)
                    && a.sequenceNumber() == b.sequenceNumber() && a.isAdd() && b.isAdd()
                    && (comparator == null || comparator.compare(a.value(), b.value()) == 0)
                    && unequalPayload;
            return map("case", label, "inputReaders", inputs,
                    "algorithm", map("class", "org.apache.paimon.mergetree.compact.SortMergeReader", "engine", engine.name(),
                            "mergeFunction", "DeduplicateMergeFunction", "keyComparator", "single INT key ascending",
                            "userSequenceFields", ascending == null ? List.of() : List.of("version"),
                            "userSequenceAscending", ascending, "ignoreDelete", ignoreDelete, "readersReversed", reverse),
                    "resultBeforeDropDelete", output,
                    "derivedAfterDropRetractsPayloads", output.get(0).get("add").equals(true) ? List.of(output.get(0).get("payload")) : List.of(),
                    "finiteProfileDisposition", ambiguous ? "UnsupportedAmbiguousEqualSequence" : "ReferenceOnlyNotApplicationAdmission");
        }
    }

    private static List<Map<String, Object>> sortCases() throws Exception {
        List<Map<String, Object>> cases = new ArrayList<>();
        for (var engine : CoreOptions.SortEngine.values()) for (boolean reverse : List.of(false, true)) {
            cases.add(sortCase("equal-seq-add-delete", kv(10, RowKind.INSERT, "add", 1, 0), kv(10, RowKind.DELETE, "del", 1, 5), reverse, false, null, engine));
            cases.add(sortCase("equal-seq-update-after-before", kv(10, RowKind.UPDATE_AFTER, "add", 1, 0), kv(10, RowKind.UPDATE_BEFORE, "del", 1, 5), reverse, false, null, engine));
            cases.add(sortCase("equal-seq-add-add-different-values", kv(10, RowKind.INSERT, "A", 1, 0), kv(10, RowKind.INSERT, "B", 1, 5), reverse, false, null, engine));
            cases.add(sortCase("higher-seq-delete", kv(10, RowKind.INSERT, "add", 1, 0), kv(11, RowKind.DELETE, "del", 1, 5), reverse, false, null, engine));
            cases.add(sortCase("ignore-higher-seq-delete", kv(10, RowKind.INSERT, "add", 1, 0), kv(11, RowKind.DELETE, "del", 1, 5), reverse, true, null, engine));
            cases.add(sortCase("user-seq-before-internal-ascending", kv(10, RowKind.INSERT, "source2", 2, 0), kv(11, RowKind.INSERT, "source1", 1, 5), reverse, false, true, engine));
            cases.add(sortCase("user-seq-before-internal-descending", kv(10, RowKind.INSERT, "source2", 2, 0), kv(11, RowKind.INSERT, "source1", 1, 5), reverse, false, false, engine));
            cases.add(sortCase("equal-user-seq-internal-tiebreak", kv(10, RowKind.INSERT, "internal10", 1, 0), kv(11, RowKind.INSERT, "internal11", 1, 5), reverse, false, true, engine));
        }
        if (cases.size() != 32) throw new IllegalStateException("expected 32 reference sort cases");
        return cases;
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 3) throw new IllegalArgumentException("usage: PaimonPkOracleObserver frozen-fixture-root new-/tmp-report.json observer-source.java");
        Path root = Path.of(args[0]).toRealPath();
        Path requested = Path.of(args[1]).toAbsolutePath().normalize();
        Path parent = requested.getParent().toRealPath();
        if (!parent.startsWith(Path.of("/tmp").toRealPath()) || parent.startsWith(root)) throw new IllegalArgumentException("new report must be under /tmp outside fixture root");
        Path output = parent.resolve(requested.getFileName());
        if (Files.exists(output, LinkOption.NOFOLLOW_LINKS)) throw new IllegalArgumentException("report already exists");
        Path source = Path.of(args[2]).toRealPath();
        String sourceSha = sha(bounded(source, 128 * 1024));
        JsonNode inventory = fixtureInventory(root);
        List<Map<String, Object>> jars = runtime(root);
        List<Map<String, Object>> physical = new ArrayList<>();
        for (JsonNode item : inventory.required("files")) {
            String relative = item.required("path").asText();
            if ((relative.startsWith("pk_mor/") || relative.startsWith("pk_dv/")) && relative.endsWith(".parquet")) {
                if (physical.size() >= 8) throw new IllegalStateException("finite physical file count");
                physical.add(physical(root, root.resolve(relative)));
            }
        }
        if (physical.size() != 8) throw new IllegalStateException("expected eight existing PK physical files, including historical inactive files");
        List<Map<String, Object>> vectors = deletionVectors(root);
        List<Map<String, Object>> cases = sortCases();
        Map<String, Object> classes = new LinkedHashMap<>();
        for (Class<?> type : List.of(KeyValue.class, SortMergeReader.class, SortMergeReaderWithMinHeap.class,
                SortMergeReaderWithLoserTree.class, DeduplicateMergeFunction.class, DeletionVector.class,
                BitmapDeletionVector.class, ParquetFileReader.class, ParquetInputFile.class, GroupRecordConverter.class,
                FileStoreTableFactory.class, IndexManifestEntry.class, SerializationUtils.class, UserDefinedSeqComparator.class)) {
            classes.put(type.getName(), classSha(type));
        }
        fixtureInventory(root);
        if (!sourceSha.equals(sha(bounded(source, 128 * 1024)))) throw new IllegalStateException("observer source changed");
        Map<String, Object> report = map("schemaVersion", "prisena-paimon-pk-reference-oracle-v1",
                "scope", "Official Java reference observations only; no application/Rust/native/INT8/source/PW/row admission",
                "referenceSourceCommit", COMMIT, "sourceToJarRebuildClaim", false,
                "observerSourceSha256", sourceSha, "loadedObserverClassSha256", classSha(PaimonPkOracleObserver.class),
                "apiClassSha256", classes, "runtimeJars", jars,
                "javaRuntime", map("version", System.getProperty("java.runtime.version"), "vendor", System.getProperty("java.vendor")),
                "fixtureInput", map("id", "paimon-standard-v1", "inventorySha256", INVENTORY_SHA,
                        "provenanceSha256", PROVENANCE_SHA, "tableFiles", 77, "tableBytes", 88880, "unchanged", true,
                        "physicalSelection", "Eight PK Parquets explicitly named by frozen inventory, including historical inactive files; not a table read recipe"),
                "policyAnnotationMeaning", "UnsupportedAmbiguousEqualSequence is the proposed finite profile refusal, separate from actual official sort output; no invented tie-break",
                "derivedProjectionMeaning", "derivedAfterDropRetractsPayloads is an isAdd projection of the official pre-drop result, not a table query observation",
                "physicalFiles", physical, "deletionVectors", vectors, "officialSortMergeCases", cases);
        byte[] bytes = (JsonSerdeUtil.toJson(report) + "\n").getBytes(StandardCharsets.UTF_8);
        if (bytes.length > 256 * 1024) throw new IllegalStateException("finite report bytes");
        Files.write(output, bytes, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE, LinkOption.NOFOLLOW_LINKS);
        System.out.println("Observed physicalFiles=8 DV=2 sortCases=32 reportBytes=" + bytes.length + " SHA256=" + sha(bytes));
    }
}
