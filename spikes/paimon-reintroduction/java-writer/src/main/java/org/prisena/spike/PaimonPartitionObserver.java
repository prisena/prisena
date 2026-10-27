package org.prisena.spike;

import org.apache.paimon.CoreOptions;
import org.apache.paimon.data.BinaryRow;
import org.apache.paimon.data.BinaryString;
import org.apache.paimon.data.GenericRow;
import org.apache.paimon.data.serializer.InternalRowSerializer;
import org.apache.paimon.options.ConfigOption;
import org.apache.paimon.shade.jackson2.com.fasterxml.jackson.databind.JsonNode;
import org.apache.paimon.types.DataField;
import org.apache.paimon.types.DataType;
import org.apache.paimon.types.DataTypes;
import org.apache.paimon.types.RowType;
import org.apache.paimon.utils.InternalRowPartitionComputer;
import org.apache.paimon.utils.JsonSerdeUtil;
import org.apache.paimon.utils.PartitionPathUtils;
import org.apache.paimon.utils.ProjectedRow;
import org.apache.paimon.utils.SerializationUtils;

import java.io.InputStream;
import java.nio.ByteOrder;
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

/** Official, offline partition wire/path observation; no table or writer I/O. */
public final class PaimonPartitionObserver {
    private static final String COMMIT = "3a5ffe7870697e2c2605e63413fb5ac5800aae7e";

    private static Map<String, Object> map(Object... items) {
        Map<String, Object> out = new LinkedHashMap<>();
        for (int i = 0; i < items.length; i += 2) out.put((String) items[i], items[i + 1]);
        return out;
    }

    private static String sha(InputStream in) throws Exception {
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        byte[] block = new byte[8192];
        for (int n; (n = in.read(block)) >= 0;) digest.update(block, 0, n);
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

    private static List<Map<String, Object>> fields(RowType type) {
        List<Map<String, Object>> result = new ArrayList<>();
        for (DataField field : type.getFields()) {
            result.add(map("id", field.id(), "name", field.name(),
                    "type", field.type().asSQLString(), "kind", field.type().getTypeRoot().name(),
                    "nullable", field.type().isNullable()));
        }
        return result;
    }

    private static Map<String, Object> schema(RowType type, List<String> keys,
                                               String defaultName, boolean legacy) {
        List<Map<String, Object>> declarations = new ArrayList<>();
        int highest = -1;
        for (DataField field : type.getFields()) {
            highest = Math.max(highest, field.id());
            declarations.add(map("id", field.id(), "name", field.name(), "type", field.type().asSQLString()));
        }
        return map("version", 3, "id", 0, "fields", declarations, "highestFieldId", highest,
                "partitionKeys", keys, "primaryKeys", List.of(), "options", map(
                        CoreOptions.PARTITION_DEFAULT_NAME.key(), defaultName,
                        CoreOptions.PARTITION_GENERATE_LEGACY_NAME.key(), Boolean.toString(legacy),
                        CoreOptions.FORMAT_TABLE_PARTITION_ONLY_VALUE_IN_PATH.key(), "false"),
                "timeMillis", 0);
    }

    private static Object internal(DataType type, Object value) {
        if (value == null) return null;
        return switch (type.getTypeRoot()) {
            case VARCHAR -> BinaryString.fromString((String) value);
            case INTEGER, DATE -> ((Number) value).intValue();
            case BIGINT -> ((Number) value).longValue();
            case BOOLEAN -> (Boolean) value;
            default -> throw new IllegalArgumentException("helper type outside declared scalar inventory");
        };
    }

    private static Map<String, Object> observe(String id, RowType sourceType,
            List<String> keys, List<Object> sourceValues, String defaultName,
            boolean legacy, boolean boundedProfile, boolean expectPathError) {
        GenericRow source = new GenericRow(sourceType.getFieldCount());
        for (int i = 0; i < sourceType.getFieldCount(); i++) {
            source.setField(i, internal(sourceType.getTypeAt(i), sourceValues.get(i)));
        }
        RowType partitionType = sourceType.project(keys);
        // The manifest partition is ONLY the ordered partition projection.
        // Both projection and BinaryRow construction use official Java APIs.
        BinaryRow row = new InternalRowSerializer(partitionType).toBinaryRow(
                ProjectedRow.from(partitionType, sourceType).replaceRow(source)).copy();
        byte[] wire = SerializationUtils.serializeBinaryRow(row);
        BinaryRow roundtrip = SerializationUtils.deserializeBinaryRow(wire);
        if (!row.equals(roundtrip)) throw new IllegalStateException("official wire round-trip differs");
        List<Object> values = new ArrayList<>();
        List<Integer> projection = new ArrayList<>();
        for (String key : keys) {
            int index = sourceType.getFieldIndex(key);
            projection.add(index); values.add(sourceValues.get(index));
        }
        Map<String, Object> result = map("id", id, "schema", schema(sourceType, keys, defaultName, legacy),
                "fields", fields(sourceType), "partitionFields", fields(partitionType),
                "partitionKeys", keys, "sourceValues", sourceValues, "partitionSourceIndices", projection,
                "values", values, "legacyName", legacy, "defaultName", defaultName,
                "onlyValueInPath", false, "boundedProfile", boundedProfile,
                "arity", row.getFieldCount(), "nullBitmapBytes", BinaryRow.calculateBitSetWidthInBytes(row.getFieldCount()),
                "fixedPartBytes", row.getFixedLengthPartSize(),
                "wireHex", HexFormat.of().formatHex(wire), "memoryHex", HexFormat.of().formatHex(row.toBytes()));
        try {
            LinkedHashMap<String, String> parts = new InternalRowPartitionComputer(
                    defaultName, sourceType, keys.toArray(String[]::new), legacy).generatePartValues(source);
            List<Map<String, Object>> partValues = new ArrayList<>();
            for (Map.Entry<String, String> part : parts.entrySet()) {
                partValues.add(map("key", part.getKey(), "value", part.getValue()));
            }
            result.put("partValues", partValues);
            String path = PartitionPathUtils.generatePartitionPath(parts);
            String name = PartitionPathUtils.generatePartitionName(parts, false);
            result.put("outcome", "path"); result.put("relativePath", path); result.put("partitionName", name);
            if (expectPathError) throw new IllegalStateException("expected official path error was absent");
        } catch (IllegalArgumentException error) {
            result.put("outcome", "path-error");
            result.put("pathFailure", map("class", error.getClass().getName(), "message", error.getMessage()));
            if (!expectPathError && boundedProfile) throw error;
        }
        return result;
    }

    private static RowType single(String name, DataType type) {
        return RowType.of(new DataField(0, name, type));
    }

    private static void scalar(List<Map<String, Object>> cases, String id, DataType type,
                               Object value, String defaultName, boolean bounded) {
        for (boolean legacy : List.of(false, true)) {
            cases.add(observe(id + (legacy ? "-legacy" : "-cast"), single("p", type), List.of("p"),
                    Arrays.asList(value), defaultName, legacy, bounded, false));
        }
    }

    private static List<Map<String, Object>> cases(String defaultName) {
        List<Map<String, Object>> result = new ArrayList<>();
        for (boolean legacy : List.of(false, true)) {
            result.add(observe("empty" + legacy, single("payload", DataTypes.INT().notNull()),
                    List.of(), List.of(1), defaultName, legacy, true, false));
        }
        for (int length = 0; length <= 9; length++) {
            scalar(result, "string-bytes-" + length, DataTypes.STRING(), "a".repeat(length), defaultName, true);
        }
        Object[][] strings = {{"null", null}, {"space", " "}, {"ascii-whitespace", " \t\n\r\f"},
                {"control-001c", "\u001c"}, {"nbsp", "\u00a0"}, {"next-line-0085", "\u0085"},
                {"figure-space-2007", "\u2007"}, {"narrow-nbsp-202f", "\u202f"},
                {"em-space-2003", "\u2003"}, {"non-bmp", "中🚀"},
                {"utf8-seven-bytes", "éééa"}, {"utf8-eight-bytes", "éééé"},
                {"dot", "."}, {"dotdot", ".."}};
        for (Object[] item : strings) scalar(result, "string-" + item[0], DataTypes.STRING(), item[1], defaultName, true);
        StringBuilder ascii = new StringBuilder();
        for (int c = 0; c < 128; c++) ascii.append((char) c);
        scalar(result, "all-ascii", DataTypes.STRING(), ascii.toString(), defaultName, true);
        scalar(result, "int-min", DataTypes.INT().notNull(), Integer.MIN_VALUE, defaultName, true);
        scalar(result, "int-max", DataTypes.INT(), Integer.MAX_VALUE, defaultName, true);
        scalar(result, "bigint-min", DataTypes.BIGINT().notNull(), Long.MIN_VALUE, defaultName, true);
        scalar(result, "bigint-max", DataTypes.BIGINT(), Long.MAX_VALUE, defaultName, true);
        scalar(result, "boolean-false", DataTypes.BOOLEAN(), false, defaultName, true);
        scalar(result, "boolean-true", DataTypes.BOOLEAN().notNull(), true, defaultName, true);
        for (DataType type : List.of(DataTypes.INT(), DataTypes.BIGINT(), DataTypes.BOOLEAN(), DataTypes.DATE())) {
            scalar(result, "null-" + type.getTypeRoot().name(), type, null, defaultName, true);
        }
        for (int day : new int[]{-719162, -141427, -1, 0, 11016, 2932896}) {
            scalar(result, "date-" + day, DataTypes.DATE(), day, defaultName, true);
        }
        // Wider official successes/errors remain evidence, not mandatory Rust support.
        for (int day : new int[]{Integer.MIN_VALUE, -719163, 2932897, Integer.MAX_VALUE}) {
            for (boolean legacy : List.of(false, true)) {
                result.add(observe("date-outside-" + day + "-" + legacy, single("p", DataTypes.DATE()),
                        List.of("p"), List.of(day), defaultName, legacy, legacy, false));
            }
        }
        for (boolean legacy : List.of(false, true)) {
            RowType projected = RowType.of(new DataField(7, "payload", DataTypes.INT().notNull()),
                    new DataField(40, "p_string", DataTypes.STRING()), new DataField(5, "p_int", DataTypes.INT().notNull()),
                    new DataField(99, "p_date", DataTypes.DATE()));
            result.add(observe("projection-" + legacy, projected, List.of("p_date", "p_int", "p_string"),
                    List.of(999, "x/y", 7, -1), defaultName, legacy, true, false));
            result.add(observe("escaped-key-" + legacy, single("k#%'*/:=?\\{}[]^", DataTypes.STRING()),
                    List.of("k#%'*/:=?\\{}[]^"), List.of("v#%'*/:=?\\{}[]^"), defaultName, legacy, true, false));
            for (Object value : Arrays.asList(null, " \t")) {
                result.add(observe("custom-default-" + (value == null ? "null" : "blank") + "-" + legacy,
                        single("p", DataTypes.STRING()), List.of("p"), Arrays.asList(value),
                        "custom /%#=?🚀", legacy, true, false));
            }
            for (int arity : new int[]{56, 57, 63, 64}) {
                List<DataField> fields = new ArrayList<>(); List<String> keys = new ArrayList<>(); List<Object> values = new ArrayList<>();
                for (int i = 0; i < arity; i++) {
                    fields.add(new DataField(i, "p" + i, DataTypes.INT())); keys.add("p" + i);
                    values.add(Set.of(0, 55, 56, 62, 63).contains(i) ? null : -i);
                }
                result.add(observe("bitmap-" + arity + "-" + legacy, new RowType(fields), keys, values, defaultName, legacy, true, false));
            }
        }
        return result;
    }

    private static Map<String, Object> option(ConfigOption<?> value) {
        return map("key", value.key(), "defaultValue", value.defaultValue());
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 3) throw new IllegalArgumentException("usage: source.java writer-PROVENANCE.json new-/tmp-output-directory");
        Path source = Path.of(args[0]).toRealPath(); Path provenance = Path.of(args[1]).toRealPath();
        Path requested = Path.of(args[2]).toAbsolutePath().normalize();
        Path parent = requested.getParent().toRealPath();
        if (!parent.startsWith(Path.of("/tmp").toRealPath())) throw new IllegalArgumentException("output must be under /tmp");
        Path output = parent.resolve(requested.getFileName());
        Files.createDirectory(output); // Exclusive directory; never overwrite an older run.
        if (!Files.isRegularFile(source, LinkOption.NOFOLLOW_LINKS) || Files.size(source) > 128 * 1024)
            throw new IllegalArgumentException("source must be a bounded ordinary file");
        String sourceSha = sha(source);
        JsonNode expected = JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(Files.readAllBytes(provenance));
        Map<String, JsonNode> expectedJars = new LinkedHashMap<>();
        for (JsonNode item : expected.required("writerRuntime").required("runtimeArtifacts")) expectedJars.put(item.required("file").asText(), item);
        List<Map<String, Object>> jars = new ArrayList<>(); Set<String> seen = new TreeSet<>();
        for (String item : System.getProperty("java.class.path").split(java.io.File.pathSeparator)) {
            Path path = Path.of(item); if (Files.isDirectory(path)) continue;
            String name = path.getFileName().toString(); JsonNode literal = expectedJars.get(name);
            if (literal == null || !seen.add(name) || Files.size(path) != literal.required("bytes").asLong()
                    || !sha(path).equals(literal.required("sha256").asText())) throw new IllegalStateException("runtime jar differs: " + name);
            jars.add(map("file", name, "bytes", Files.size(path), "sha256", sha(path)));
        }
        if (seen.size() != 9 || !seen.equals(expectedJars.keySet())) throw new IllegalStateException("runtime must be exact existing nine-jar cohort");
        String defaultName = CoreOptions.PARTITION_DEFAULT_NAME.defaultValue();
        List<Map<String, Object>> cases = cases(defaultName); List<Map<String, Object>> negatives = new ArrayList<>();
        for (boolean legacy : List.of(false, true)) negatives.add(observe("empty-default-" + legacy,
                single("p", DataTypes.STRING()), List.of("p"), Arrays.asList((Object) null), "", legacy, true, true));
        Map<String, Object> classHashes = new LinkedHashMap<>();
        for (Class<?> type : List.of(InternalRowPartitionComputer.class, PartitionPathUtils.class,
                SerializationUtils.class, InternalRowSerializer.class, BinaryRow.class, ProjectedRow.class, CoreOptions.class)) {
            classHashes.put(type.getName(), classSha(type));
        }
        if (!sha(source).equals(sourceSha)) throw new IllegalStateException("helper source changed during observation");
        Map<String, Object> report = map("schemaVersion", "prisena-paimon-partition-binary-oracle-v1",
                "scope", "Official Java partition projection/wire/key=value paths only; no Rust/native/provider/rows authority",
                "status", "passed-official-partition-observations", "officialRelease", map(
                        "coordinate", "org.apache.paimon:paimon-bundle:2.1.0", "referenceSourceCommit", COMMIT,
                        "sourceToJarRebuildClaim", false),
                "defaults", List.of(option(CoreOptions.PARTITION_DEFAULT_NAME), option(CoreOptions.PARTITION_GENERATE_LEGACY_NAME),
                        option(CoreOptions.FORMAT_TABLE_PARTITION_ONLY_VALUE_IN_PATH)),
                "helperSourceSha256", sourceSha, "loadedHelperClassSha256", classSha(PaimonPartitionObserver.class),
                "apiClassSha256", classHashes, "runtimeJars", jars,
                "javaRuntime", map("version", System.getProperty("java.runtime.version"), "vendor", System.getProperty("java.vendor"),
                        "nativeByteOrder", ByteOrder.nativeOrder().toString(), "binaryRowLittleEndian", BinaryRow.LITTLE_ENDIAN),
                "wireRepresentation", "Official SerializationUtils.serializeBinaryRow; BE arity then BinaryRow memory; INSERT row kind",
                "pathAPI", "InternalRowPartitionComputer.generatePartValues then PartitionPathUtils.generatePartitionPath; key=value only; original trailing slash preserved",
                "machineClasspathRecordedOnlyInTemporaryRun", true,
                "caseCount", cases.size(), "negativeCaseCount", negatives.size(), "cases", cases, "negativeCases", negatives);
        byte[] bytes = (JsonSerdeUtil.toJson(report) + "\n").getBytes(StandardCharsets.UTF_8);
        Files.write(output.resolve("oracle.json"), bytes, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE, LinkOption.NOFOLLOW_LINKS);
        System.out.println("Observed " + cases.size() + " cases and " + negatives.size() + " official path refusals; oracle SHA256 " + sha(output.resolve("oracle.json")));
    }
}
