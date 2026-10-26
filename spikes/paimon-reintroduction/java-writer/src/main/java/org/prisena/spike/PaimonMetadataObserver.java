package org.prisena.spike;

import org.apache.paimon.Snapshot;
import org.apache.paimon.catalog.CatalogContext;
import org.apache.paimon.data.BinaryRow;
import org.apache.paimon.data.InternalRow;
import org.apache.paimon.fs.FileIO;
import org.apache.paimon.index.DeletionVectorMeta;
import org.apache.paimon.index.IndexFileMeta;
import org.apache.paimon.io.DataFileMeta;
import org.apache.paimon.manifest.FileEntry;
import org.apache.paimon.manifest.IndexManifestEntry;
import org.apache.paimon.manifest.ManifestEntry;
import org.apache.paimon.manifest.ManifestFileMeta;
import org.apache.paimon.reader.RecordReader;
import org.apache.paimon.shade.jackson2.com.fasterxml.jackson.databind.JsonNode;
import org.apache.paimon.table.FileStoreTable;
import org.apache.paimon.table.FileStoreTableFactory;
import org.apache.paimon.table.source.DataSplit;
import org.apache.paimon.table.source.DeletionFile;
import org.apache.paimon.table.source.ReadBuilder;
import org.apache.paimon.table.source.Split;
import org.apache.paimon.table.source.TableScan;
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
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.stream.Stream;

/** Read-only official Java metadata/row observer, independent of the Rust leaf. */
public final class PaimonMetadataObserver {
    private static final List<String> TABLES = List.of("append", "pk_mor", "pk_dv");

    private static Map<String, Object> map(Object... pairs) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (int index = 0; index < pairs.length; index += 2) {
            result.put((String) pairs[index], pairs[index + 1]);
        }
        return result;
    }

    private static String sha(InputStream stream) throws Exception {
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        byte[] buffer = new byte[8192];
        int count;
        while ((count = stream.read(buffer)) >= 0) {
            digest.update(buffer, 0, count);
        }
        return HexFormat.of().formatHex(digest.digest());
    }

    private static String sha(Path path) throws Exception {
        try (InputStream stream = Files.newInputStream(path)) {
            return sha(stream);
        }
    }

    private static String hex(byte[] bytes) {
        return bytes == null ? null : HexFormat.of().formatHex(bytes);
    }

    private static String hex(BinaryRow row) {
        return row == null ? null : hex(SerializationUtils.serializeBinaryRow(row));
    }

    private static String memoryHex(BinaryRow row) {
        return row == null ? null : hex(row.toBytes());
    }

    private static Map<String, Object> identity(BinaryRow partition, int bucket, DataFileMeta file) {
        // The seven original FileEntry.Identifier components; Schema ID is
        // separate file evidence and never silently added to this identity.
        return map("partitionHex", hex(partition), "bucket", bucket, "level", file.level(),
                "fileName", file.fileName(), "extraFiles", file.extraFiles(),
                "embeddedIndexHex", hex(file.embeddedIndex()),
                "externalPath", file.externalPath().orElse(null));
    }

    private static Map<String, Object> file(BinaryRow partition, int bucket, DataFileMeta file) {
        return map("identity", identity(partition, bucket, file), "schemaId", file.schemaId(),
                "partitionMemoryHex", memoryHex(partition),
                "fileSize", file.fileSize(), "physicalRowCount", file.rowCount(),
                "minKeyHex", hex(file.minKey()), "maxKeyHex", hex(file.maxKey()),
                "minKeyMemoryHex", memoryHex(file.minKey()), "maxKeyMemoryHex", memoryHex(file.maxKey()),
                "minSequenceNumber", file.minSequenceNumber(),
                "maxSequenceNumber", file.maxSequenceNumber(),
                "deleteRowCount", file.deleteRowCount().orElse(null),
                "creationTimeMillis", file.creationTime() == null ? null : file.creationTimeEpochMillis(),
                "fileSource", file.fileSource().map(Enum::name).orElse(null),
                "valueStatsCols", file.valueStatsCols(), "firstRowId", file.firstRowId(),
                "writeCols", file.writeCols(), "writeColsSequences", file.writeColsSequences());
    }

    private static Map<String, Object> deletion(DeletionFile file) {
        return file == null ? null : map("path", file.path(), "offset", file.offset(),
                "length", file.length(), "cardinality", file.cardinality());
    }

    private static String identityKey(Map<String, Object> file) {
        return JsonSerdeUtil.toJson(file.get("identity"));
    }

    private static void verifyFiles(Path root, JsonNode inventory) throws Exception {
        Set<Path> expected = new TreeSet<>();
        long bytes = 0;
        for (JsonNode item : inventory.required("files")) {
            Path relative = Path.of(item.required("path").asText());
            if (relative.isAbsolute() || relative.getNameCount() < 2
                    || !TABLES.contains(relative.getName(0).toString())
                    || !relative.normalize().equals(relative)) {
                throw new IllegalArgumentException("noncanonical fixture inventory path");
            }
            Path path = root.resolve(relative);
            if (!Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)
                    || !expected.add(relative)
                    || Files.size(path) != item.required("bytes").asLong()
                    || !sha(path).equals(item.required("sha256").asText())) {
                throw new IllegalStateException("fixture inventory/hash differs: " + relative);
            }
            bytes += Files.size(path);
        }
        Set<Path> actual = new TreeSet<>();
        for (String table : TABLES) {
            Path directory = root.resolve(table);
            if (!Files.isDirectory(directory, LinkOption.NOFOLLOW_LINKS)) {
                throw new IllegalStateException("fixture table must be a no-follow directory");
            }
            try (Stream<Path> files = Files.walk(directory)) {
                for (Path path : files.toList()) {
                    if (Files.isSymbolicLink(path)) {
                        throw new IllegalStateException("fixture links are refused");
                    }
                    if (Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) {
                        actual.add(root.relativize(path));
                    }
                }
            }
        }
        if (!actual.equals(expected) || expected.size() != 77 || bytes != 88880) {
            throw new IllegalStateException("expected the frozen 77-file/88880-byte current corpus");
        }
    }

    private static List<Map<String, Object>> runtimeArtifacts(JsonNode provenance) throws Exception {
        Map<String, JsonNode> expected = new LinkedHashMap<>();
        for (JsonNode artifact : provenance.required("writerRuntime").required("runtimeArtifacts")) {
            expected.put(artifact.required("file").asText(), artifact);
        }
        List<Map<String, Object>> artifacts = new ArrayList<>();
        for (String entry : System.getProperty("java.class.path").split(java.io.File.pathSeparator)) {
            Path path = Path.of(entry);
            if (!entry.endsWith(".jar")) {
                continue;
            }
            JsonNode wanted = expected.remove(path.getFileName().toString());
            String digest = sha(path);
            if (wanted == null || Files.size(path) != wanted.required("bytes").asLong()
                    || !digest.equals(wanted.required("sha256").asText())) {
                throw new IllegalStateException("observer runtime artifact graph differs");
            }
            artifacts.add(map("path", path.toAbsolutePath().toString(), "bytes", Files.size(path),
                    "sha256", digest));
        }
        if (!expected.isEmpty() || artifacts.size() != 9) {
            throw new IllegalStateException("observer requires the frozen nine-jar graph");
        }
        return artifacts;
    }

    private static Map<String, Object> observe(Path root, JsonNode oracle) throws Exception {
        String name = oracle.required("table").asText();
        long snapshotId = oracle.required("snapshotId").asLong();
        if (!TABLES.contains(name) || snapshotId <= 0) {
            throw new IllegalArgumentException("unexpected literal oracle selection");
        }
        Path local = root.resolve(name);
        org.apache.paimon.fs.Path path = new org.apache.paimon.fs.Path(local.toUri().toString());
        try (FileIO io = FileIO.get(path, CatalogContext.create(path))) {
            FileStoreTable original = FileStoreTableFactory.create(io, path);
            FileStoreTable table = original.copy(Map.of("scan.snapshot-id", Long.toString(snapshotId)));
            Snapshot snapshot = table.snapshot(snapshotId);
            if (snapshot.id() != snapshotId || snapshot.schemaId() != oracle.required("schemaId").asLong()) {
                throw new IllegalStateException("official Snapshot binding differs");
            }

            List<Map<String, Object>> manifestOccurrences = new ArrayList<>();
            List<ManifestEntry> entries = new ArrayList<>();
            for (String role : List.of("base", "delta")) {
                String list = role.equals("base") ? snapshot.baseManifestList() : snapshot.deltaManifestList();
                for (ManifestFileMeta meta : table.manifestListReader().read(list)) {
                    List<ManifestEntry> decoded = table.manifestFileReader().read(meta.fileName());
                    manifestOccurrences.add(map("role", role, "manifestList", list,
                            "fileName", meta.fileName(), "fileSize", meta.fileSize(),
                            "declaredAdds", meta.numAddedFiles(), "declaredDeletes", meta.numDeletedFiles(),
                            "decodedEntries", decoded.size()));
                    entries.addAll(decoded);
                }
            }
            List<Map<String, Object>> active = new ArrayList<>();
            for (ManifestEntry entry : FileEntry.mergeEntries(entries)) {
                Map<String, Object> item = file(entry.partition(), entry.bucket(), entry.file());
                item.put("kind", entry.kind().name());
                active.add(item);
            }
            active.sort(Comparator.comparing(PaimonMetadataObserver::identityKey));

            List<Map<String, Object>> indexEntries = new ArrayList<>();
            if (snapshot.indexManifest() != null) {
                for (IndexManifestEntry entry : table.indexManifestFileReader().read(snapshot.indexManifest())) {
                    IndexFileMeta index = entry.indexFile();
                    List<Map<String, Object>> ranges = null;
                    if (index.dvRanges() != null) {
                        ranges = new ArrayList<>();
                        for (Map.Entry<String, DeletionVectorMeta> range : index.dvRanges().entrySet()) {
                            DeletionVectorMeta value = range.getValue();
                            ranges.add(value == null ? null : map("dataFileName", range.getKey(),
                                    "offset", value.offset(), "length", value.length(),
                                    "cardinality", value.cardinality()));
                        }
                    }
                    if (index.globalIndexMeta() != null) {
                        throw new IllegalStateException("global index is outside this finite fixture observer");
                    }
                    indexEntries.add(map("kind", entry.kind().name(), "partitionHex", hex(entry.partition()),
                            "partitionMemoryHex", memoryHex(entry.partition()),
                            "bucket", entry.bucket(), "indexType", index.indexType(), "fileName", index.fileName(),
                            "fileSize", index.fileSize(), "rowCount", index.rowCount(), "dvRanges", ranges,
                            "externalPath", index.externalPath(), "globalIndexMeta", null));
                }
            }

            ReadBuilder builder = table.newReadBuilder();
            TableScan.Plan plan = builder.newScan().plan();
            List<Map<String, Object>> splits = new ArrayList<>();
            List<Map<String, Object>> planned = new ArrayList<>();
            for (Split split : plan.splits()) {
                if (!(split instanceof DataSplit data) || data.snapshotId() != snapshotId) {
                    throw new IllegalStateException("official plan did not retain the requested Snapshot");
                }
                List<Map<String, Object>> files = new ArrayList<>();
                List<DeletionFile> deletions = data.deletionFiles().orElse(null);
                if (deletions != null && deletions.size() != data.dataFiles().size()) {
                    throw new IllegalStateException("official deletion metadata/file arities differ");
                }
                for (int ordinal = 0; ordinal < data.dataFiles().size(); ordinal++) {
                    Map<String, Object> item = file(data.partition(), data.bucket(), data.dataFiles().get(ordinal));
                    item.put("deletionFile", deletions == null ? null : deletion(deletions.get(ordinal)));
                    files.add(item);
                    planned.add(item);
                }
                splits.add(map("snapshotId", data.snapshotId(), "partitionHex", hex(data.partition()),
                        "partitionMemoryHex", memoryHex(data.partition()),
                        "bucket", data.bucket(), "bucketPath", data.bucketPath(), "totalBuckets", data.totalBuckets(),
                        "rawConvertible", data.rawConvertible(), "isStreaming", data.isStreaming(),
                        "physicalRowCount", data.rowCount(), "deletionFilesDeclared", deletions != null,
                        "dataFiles", files));
            }
            List<List<Object>> rows = new ArrayList<>();
            try (RecordReader<InternalRow> reader = builder.newRead().executeFilter().createReader(plan)) {
                reader.forEachRemaining(row -> rows.add(Arrays.asList(row.getInt(0),
                        row.isNullAt(1) ? null : row.getString(1).toString())));
            }
            rows.sort(Comparator.comparingInt((List<Object> row) -> (Integer) row.get(0))
                    .thenComparing(row -> (String) row.get(1), Comparator.nullsFirst(Comparator.naturalOrder())));
            if (!JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.valueToTree(rows).equals(oracle.required("expectedRows"))) {
                throw new AssertionError("literal Java rows differ for " + name + " Snapshot " + snapshotId);
            }
            Set<String> metadataKeys = new TreeSet<>();
            Set<String> planKeys = new TreeSet<>();
            active.forEach(item -> metadataKeys.add(identityKey(item)));
            planned.forEach(item -> planKeys.add(identityKey(item)));
            Set<String> metadataOnly = new TreeSet<>(metadataKeys); metadataOnly.removeAll(planKeys);
            Set<String> planOnly = new TreeSet<>(planKeys); planOnly.removeAll(metadataKeys);
            return map("table", name, "snapshotId", snapshotId, "schemaId", snapshot.schemaId(),
                    "literalRowsPassed", true, "logicalRows", rows, "manifestOccurrences", manifestOccurrences,
                    "decodedManifestEntryOccurrences", entries.size(), "officialMetadataActiveFiles", active,
                    "officialBatchDataSplits", splits, "metadataActiveNotSelectedByPlan", metadataOnly,
                    "planIdentitiesNotInMetadataActive", planOnly,
                    "indexManifest", snapshot.indexManifest(), "indexManifestEntries", indexEntries);
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 2) {
            throw new IllegalArgumentException("usage: PaimonMetadataObserver <current-fixture-root> <new-output-directory>");
        }
        Path root = Path.of(args[0]).toRealPath();
        Path requested = Path.of(args[1]).toAbsolutePath().normalize();
        Path output = requested.getParent().toRealPath().resolve(requested.getFileName());
        if (output.startsWith(root)) {
            throw new IllegalArgumentException("observer output must be outside the fixture root");
        }
        Files.createDirectory(output);
        Map<String, Object> report = map("schemaVersion", "prisena-paimon-java-metadata-observer-v1",
                "scope", "Independent official Java reference metadata/rows only; no Rust/native/source or allocation authority",
                "metadataActiveDefinition", "Official FileEntry.mergeEntries over every selected base AND delta Manifest occurrence",
                "planDefinition", "Official batch DataSplit selection; not a complete metadata-active inventory",
                "binaryRowSerializedRepresentation", "partitionHex/minKeyHex/maxKeyHex use official SerializationUtils.serializeBinaryRow, including its arity prefix",
                "binaryRowMemoryRepresentation", "partitionMemoryHex/minKeyMemoryHex/maxKeyMemoryHex use BinaryRow.toBytes without the serialized arity prefix",
                "fixtureRoot", root.toString(), "status", "running");
        List<Map<String, Object>> cases = new ArrayList<>();
        report.put("cases", cases);
        try {
            Path provenancePath = root.resolve("PROVENANCE.json");
            Path inventoryPath = root.resolve("inventory.json");
            JsonNode provenance = JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(Files.readString(provenancePath));
            JsonNode inventory = JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(Files.readString(inventoryPath));
            String provenanceSha = sha(provenancePath), inventorySha = sha(inventoryPath);
            verifyFiles(root, inventory);
            report.put("provenanceSha256", provenanceSha);
            report.put("inventorySha256", inventorySha);
            report.put("runtimeArtifacts", runtimeArtifacts(provenance));
            report.put("javaVersion", System.getProperty("java.version"));
            report.put("javaVendor", System.getProperty("java.vendor"));
            Path classes = Path.of(PaimonMetadataObserver.class.getProtectionDomain().getCodeSource().getLocation().toURI());
            Path source = classes.getParent().getParent().resolve("src/main/java/org/prisena/spike/PaimonMetadataObserver.java");
            report.put("observerSourceSha256", sha(source));
            try (InputStream compiled = PaimonMetadataObserver.class.getResourceAsStream("PaimonMetadataObserver.class")) {
                if (compiled == null) { throw new IllegalStateException("missing observer class bytes"); }
                report.put("observerClassSha256", sha(compiled));
            }
            Set<String> selections = new LinkedHashSet<>();
            for (JsonNode oracle : provenance.required("oracles")) {
                String selection = oracle.required("table").asText() + ":" + oracle.required("snapshotId").asLong();
                if (!selections.add(selection)) { throw new IllegalStateException("duplicate oracle selection"); }
                cases.add(observe(root, oracle));
            }
            if (cases.size() != 10) { throw new IllegalStateException("expected ten literal Snapshot selections"); }
            verifyFiles(root, inventory);
            if (!sha(provenancePath).equals(provenanceSha) || !sha(inventoryPath).equals(inventorySha)) {
                throw new IllegalStateException("fixture provenance changed during observation");
            }
            report.put("inputFilesUnchanged", true);
            report.put("status", "passed");
        } catch (Exception | AssertionError error) {
            report.put("status", "failed");
            report.put("failure", error.toString());
            throw error;
        } finally {
            Files.writeString(output.resolve("observer.json"), JsonSerdeUtil.toJson(report) + "\n",
                    StandardCharsets.UTF_8, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE);
            System.out.println("RESULT=" + report.get("status") + " REPORT=" + output.resolve("observer.json"));
        }
    }
}
