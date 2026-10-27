package org.prisena.reference;

import org.apache.paimon.deletionvectors.BitmapDeletionVector;
import org.apache.paimon.deletionvectors.DeletionVector;
import org.apache.paimon.shade.org.roaringbitmap.ArrayContainer;
import org.apache.paimon.shade.org.roaringbitmap.BitmapContainer;
import org.apache.paimon.shade.org.roaringbitmap.RoaringBitmap;
import org.apache.paimon.shade.org.roaringbitmap.RunContainer;
import org.apache.paimon.utils.JsonSerdeUtil;
import org.apache.paimon.utils.RoaringBitmap32;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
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
import java.util.zip.CRC32;

/** Finite public-API Java observations; no table writer, reflection or application authority. */
public final class PaimonDvBitmap32Observer {
    private static final int MAX_REPORT = 1024 * 1024;
    private static final HexFormat HEX = HexFormat.of();

    private static Map<String, Object> map(Object... pairs) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (int i = 0; i < pairs.length; i += 2) result.put((String) pairs[i], pairs[i + 1]);
        return result;
    }

    private static String sha(byte[] bytes) throws Exception {
        return HEX.formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));
    }

    private static byte[] bounded(Path path, int maximum) throws Exception {
        if (!Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS) || Files.size(path) > maximum) {
            throw new IllegalArgumentException("bounded regular input required");
        }
        try (InputStream input = Files.newInputStream(path, LinkOption.NOFOLLOW_LINKS)) {
            byte[] bytes = input.readNBytes(maximum + 1);
            if (bytes.length > maximum) throw new IllegalStateException("input grew past bound");
            return bytes;
        }
    }

    private static String classSha(Class<?> type) throws Exception {
        try (InputStream input = type.getResourceAsStream("/" + type.getName().replace('.', '/') + ".class")) {
            if (input == null) throw new IllegalStateException("missing actual loaded class");
            byte[] bytes = input.readNBytes(512 * 1024 + 1);
            if (bytes.length > 512 * 1024) throw new IllegalStateException("class resource bound");
            return sha(bytes);
        }
    }

    private static List<Map<String, Object>> probes(DeletionVector vector, long[] ordinals) {
        List<Map<String, Object>> result = new ArrayList<>();
        for (long ordinal : ordinals) result.add(map("ordinal", ordinal, "deleted", vector.isDeleted(ordinal)));
        return result;
    }

    private static byte[] frame(byte[] roaring) throws Exception {
        ByteArrayOutputStream body = new ByteArrayOutputStream();
        try (DataOutputStream output = new DataOutputStream(body)) {
            output.writeInt(BitmapDeletionVector.MAGIC_NUMBER);
            output.write(roaring);
        }
        byte[] bytes = body.toByteArray();
        CRC32 crc = new CRC32(); crc.update(bytes);
        ByteArrayOutputStream stored = new ByteArrayOutputStream();
        try (DataOutputStream output = new DataOutputStream(stored)) {
            output.writeInt(bytes.length); output.write(bytes); output.writeInt((int) crc.getValue());
        }
        return stored.toByteArray();
    }

    // A descriptive observation of the actual Java serialization, not a Rust decoder input.
    private static Map<String, Object> layout(byte[] roaring) {
        ByteBuffer input = ByteBuffer.wrap(roaring).order(ByteOrder.LITTLE_ENDIAN);
        int cookie = input.getInt();
        boolean runCookie = (cookie & 65535) == 12347;
        int size = runCookie ? (cookie >>> 16) + 1 : input.getInt();
        if (size < 0 || size > 8) throw new IllegalStateException("literal container count bound");
        byte[] flags = new byte[runCookie ? (size + 7) / 8 : 0]; input.get(flags);
        List<String> kinds = new ArrayList<>();
        List<Map<String, Object>> descriptors = new ArrayList<>();
        for (int i = 0; i < size; i++) {
            int key = Short.toUnsignedInt(input.getShort());
            int cardinality = Short.toUnsignedInt(input.getShort()) + 1;
            boolean run = runCookie && (flags[i / 8] & (1 << (i % 8))) != 0;
            String kind = run ? "run" : cardinality <= 4096 ? "array" : "bitset";
            kinds.add(kind); descriptors.add(map("key", key, "cardinality", cardinality, "kind", kind));
        }
        boolean offsets = !runCookie || size >= 4;
        List<Long> starts = new ArrayList<>();
        if (offsets) for (int i = 0; i < size; i++) starts.add(Integer.toUnsignedLong(input.getInt()));
        return map("cookie", Integer.toUnsignedLong(cookie), "containerCount", size,
                "runFlagsHex", HEX.formatHex(flags), "offsetsPresent", offsets,
                "containerKinds", kinds, "descriptors", descriptors, "offsets", starts);
    }

    private static Map<String, Object> observe(String id, String origin, Map<String, Object> construction,
            byte[] roaring, long physicalRows, long[] ordinals) throws Exception {
        if (roaring.length > 64 * 1024 || ordinals.length > 16) throw new IllegalStateException("finite literal bound");
        for (long ordinal : ordinals) if (ordinal < 0 || ordinal >= physicalRows) throw new IllegalStateException("probe outside physical rows");
        // Public byte-buffer entry point consumes portable Roaring only, without the Paimon magic.
        DeletionVector decoded = BitmapDeletionVector.deserializeFromByteBuffer(ByteBuffer.wrap(roaring));
        byte[] original = frame(roaring);
        int bodyLength = original.length - 8;
        CRC32 crc = new CRC32(); crc.update(original, 4, bodyLength);
        byte[] serialized = DeletionVector.serializeToBytes(decoded);
        int serializedLength = ByteBuffer.wrap(serialized).getInt();
        DeletionVector reread;
        try (DataInputStream input = new DataInputStream(new ByteArrayInputStream(serialized))) {
            reread = DeletionVector.read(input, (long) serializedLength);
            if (input.available() != 0) throw new IllegalStateException("public read left trailing frame bytes");
        }
        DeletionVector originalRead;
        try (DataInputStream input = new DataInputStream(new ByteArrayInputStream(original))) {
            originalRead = DeletionVector.read(input, (long) bodyLength);
            if (input.available() != 0) throw new IllegalStateException("public read left original bytes");
        }
        List<Map<String, Object>> actualProbes = probes(decoded, ordinals);
        if (reread.getCardinality() != decoded.getCardinality() || originalRead.getCardinality() != decoded.getCardinality()
                || !actualProbes.equals(probes(reread, ordinals)) || !actualProbes.equals(probes(originalRead, ordinals))) {
            throw new IllegalStateException("public serialize/read facts differ");
        }
        return map("id", id, "origin", origin, "construction", construction,
                "outerIndexVersion", 1, "physicalRows", physicalRows, "cardinality", decoded.getCardinality(),
                "declaredBodyLength", bodyLength, "storedFrameBytes", original.length,
                "storedFrameOrigin", "observer-framed-candidate: BE length + BE Paimon magic + exact portable bytes + BE CRC32",
                "storedFrameHex", HEX.formatHex(original), "roaringHex", HEX.formatHex(roaring),
                "crc32Unsigned", crc.getValue(), "probes", actualProbes,
                "portableDeserialize", map("cardinality", decoded.getCardinality(), "probes", actualProbes),
                "candidateFrameRead", map("cardinality", originalRead.getCardinality(),
                        "probes", probes(originalRead, ordinals), "inputFullyConsumed", true),
                "physicalRowBoundary", map("ordinal", physicalRows, "officialIsDeleted", decoded.isDeleted(physicalRows),
                        "leafExpectation", "outOfRange", "note", "Paimon membership has no physical-row-count argument"),
                "roaringLayout", layout(roaring),
                "publicRoundtrip", map("cardinality", reread.getCardinality(), "declaredBodyLength", serializedLength,
                        "storedFrameBytes", serialized.length, "storedFrameHex", HEX.formatHex(serialized),
                        "roaringLayout", layout(Arrays.copyOfRange(serialized, 8, serialized.length - 4)),
                        "storedFrameByteIdentical", Arrays.equals(original, serialized), "probes", probes(reread, ordinals)));
    }

    private static Map<String, Object> arithmetic(long start, long step, int count) {
        return map("kind", "addArithmetic", "start", start, "step", step, "count", count);
    }

    private static Map<String, Object> literal(String id, boolean optimize, long rows, long[] ordinals,
            List<Map<String, Object>> operations) throws Exception {
        RoaringBitmap bitmap = new RoaringBitmap();
        for (Map<String, Object> operation : operations) {
            long start = ((Number) operation.get("start")).longValue();
            long step = ((Number) operation.get("step")).longValue();
            int count = ((Number) operation.get("count")).intValue();
            if (count < 0 || count > 65536 || start < 0 || step < 1) throw new IllegalStateException("literal operation bound");
            for (int i = 0; i < count; i++) {
                long value = Math.addExact(start, Math.multiplyExact(step, (long) i));
                if (value >= rows || value > 2147483646L) throw new IllegalStateException("literal physical ordinal bound");
                bitmap.add((int) value);
            }
        }
        boolean optimizationHasRun = optimize && bitmap.runOptimize();
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        try (DataOutputStream output = new DataOutputStream(bytes)) { bitmap.serialize(output); }
        return observe(id, "java-public-roaring", map("operations", operations, "runOptimize", optimize,
                "runOptimizeReturned", optimizationHasRun, "api", "RoaringBitmap.add(int); optional runOptimize(); serialize(DataOutput)"),
                bytes.toByteArray(), rows, ordinals);
    }

    private static List<Map<String, Object>> variants() throws Exception {
        List<Map<String, Object>> result = new ArrayList<>();
        result.add(literal("empty", false, 0, new long[]{}, List.of()));
        result.add(literal("array4096", false, 8192, new long[]{0, 1, 2, 4095, 8190, 8191}, List.of(arithmetic(0, 2, 4096))));
        result.add(literal("bitset4097", false, 8194, new long[]{0, 1, 2, 8191, 8192, 8193}, List.of(arithmetic(0, 2, 4097))));
        result.add(literal("fullbitset65536", false, 65537, new long[]{0, 32767, 65535, 65536}, List.of(arithmetic(0, 1, 65536))));
        result.add(literal("one-run-optimized", true, 10001, new long[]{0, 99, 100, 9999, 10000}, List.of(arithmetic(100, 1, 9900))));
        result.add(literal("three-run-containers-no-offsets", true, 327881, new long[]{99, 100, 199, 200, 131172, 131271, 327780, 327879, 327880},
                List.of(arithmetic(100, 1, 100), arithmetic(131172, 1, 100), arithmetic(327780, 1, 100))));
        result.add(literal("four-run-containers-offsets", true, 524489, new long[]{99, 100, 199, 200, 65636, 65637, 262244, 524388, 524487, 524488},
                List.of(arithmetic(100, 1, 100), arithmetic(65636, 1, 100), arithmetic(262244, 1, 100), arithmetic(524388, 1, 100))));
        result.add(literal("mixed-array-bitset-run", true, 141073, new long[]{0, 1, 7, 8, 33, 65536, 65537, 73728, 73729, 131171, 131172, 141071, 141072},
                List.of(arithmetic(1, 6, 2), arithmetic(33, 1, 1), arithmetic(65536, 2, 4097), arithmetic(131172, 1, 9900))));
        result.add(literal("signed-high-key", false, 2147483647L, new long[]{2147418111L, 2147418112L, 2147418113L, 2147483644L, 2147483645L, 2147483646L},
                List.of(arithmetic(2147418112L, 1, 1), arithmetic(2147483645L, 1, 2))));
        result.add(literal("physical-row-bound-edge", false, 2, new long[]{0, 1}, List.of(arithmetic(1, 1, 1))));
        // Independent literal portable form: two sorted, non-overlapping adjacent runs [10,14] and [15,19].
        // This is not output produced by Java runOptimize(). Public Java decoding/roundtrip is observed separately.
        byte[] adjacent = HEX.parseHex("3b300000010000090002000a0004000f000400");
        result.add(observe("synthetic-adjacent-runs", "synthetic-portable-roaring",
                map("operations", List.of(), "runOptimize", false,
                        "syntheticRoaringHex", HEX.formatHex(adjacent),
                        "literalRuns", List.of(map("start", 10, "lengthMinusOne", 4), map("start", 15, "lengthMinusOne", 4)),
                        "note", "Manually authored sorted non-overlapping adjacent runs; not Java-produced"),
                adjacent, 21, new long[]{0, 9, 10, 14, 15, 19, 20}));
        return result;
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 2) throw new IllegalArgumentException("report and copied source required");
        Path report = Path.of(args[0]).toAbsolutePath().normalize();
        Path temporary = Path.of("/tmp").toRealPath();
        Path parent = report.getParent().toRealPath();
        Path source = Path.of(args[1]).toRealPath();
        if (!parent.startsWith(temporary) || Files.exists(report, LinkOption.NOFOLLOW_LINKS)
                || !source.getParent().equals(parent) || !source.getFileName().toString().equals("PaimonDvBitmap32Observer.java")) {
            throw new IllegalArgumentException("new report and copied source in fresh temporary directory required");
        }
        Map<String, Object> classes = new LinkedHashMap<>();
        for (Class<?> type : List.of(DeletionVector.class, BitmapDeletionVector.class, RoaringBitmap32.class,
                RoaringBitmap.class, ArrayContainer.class, BitmapContainer.class, RunContainer.class)) {
            classes.put(type.getName(), classSha(type));
        }
        List<Map<String, Object>> jars = new ArrayList<>();
        String[] entries = System.getProperty("java.class.path").split(java.io.File.pathSeparator);
        if (entries.length != 10) throw new IllegalStateException("exact nine-JAR classpath required");
        for (int i = 1; i < entries.length; i++) {
            Path path = Path.of(entries[i]); byte[] bytes = bounded(path, 64 * 1024 * 1024);
            jars.add(map("file", path.getFileName().toString(), "bytes", bytes.length, "sha256", sha(bytes)));
        }
        Map<String, Object> result = map("schemaVersion", "prisena-paimon-dv-bitmap32-reference-oracle-v1",
                "scope", "Finite portable Bitmap32 reference vectors only; no native, source, P/W, rows or dependency adoption",
                "observerSourceSha256", sha(bounded(source, 128 * 1024)),
                "loadedObserverClassSha256", classSha(PaimonDvBitmap32Observer.class),
                "apiClassSha256", classes, "runtimeJars", jars,
                "javaRuntime", map("version", System.getProperty("java.runtime.version"), "vendor", System.getProperty("java.vendor")),
                "variants", variants());
        byte[] bytes = (JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.writerWithDefaultPrettyPrinter().writeValueAsString(result) + "\n").getBytes(java.nio.charset.StandardCharsets.UTF_8);
        if (bytes.length > MAX_REPORT) throw new IllegalStateException("report bound");
        Files.write(report, bytes, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE, LinkOption.NOFOLLOW_LINKS);
        System.out.println("Observed 11 finite Bitmap32 variants through public Java APIs");
    }
}
