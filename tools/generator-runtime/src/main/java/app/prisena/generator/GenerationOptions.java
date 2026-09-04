package app.prisena.generator;

import com.fasterxml.jackson.databind.JsonNode;
import java.util.HashSet;
import java.util.Set;

/** The version-2 subprocess accepts one complete, validated format-specific option object. */
sealed interface GenerationOptions permits GenerationOptions.Orc, GenerationOptions.Hudi {
  record Orc(String compression, int stripeMiB, int bufferKiB, int rowIndexStride,
             String bloomColumns, double bloomFpp) implements GenerationOptions {}

  record Hudi(String indexType, String compression, int rowGroupMiB, int pageKiB,
              int maxFileMiB) implements GenerationOptions {}

  static GenerationOptions parse(String format, JsonNode value) {
    if (format.equals("orc")) {
      exactFields(value, Set.of("compression", "stripeMiB", "bufferKiB", "rowIndexStride", "bloomColumns", "bloomFpp"));
      String compression = choice(value, "compression", Set.of("none", "zlib", "snappy", "zstd"));
      int stripe = integer(value, "stripeMiB", 1, 128);
      int buffer = integer(value, "bufferKiB", 4, 1024);
      int stride = integer(value, "rowIndexStride", 0, 1_000_000);
      if (stride > 0 && stride < 1000) throw invalid("rowIndexStride must be zero or at least 1000");
      String bloom = choice(value, "bloomColumns", Set.of("none", "keys", "all"));
      double fpp = fraction(value, "bloomFpp", 0.0001, 0.1);
      if (stride == 0 && !bloom.equals("none")) throw invalid("ORC Bloom filters require a row index");
      return new Orc(compression, stripe, buffer, stride, bloom, fpp);
    }
    if (format.equals("hudi")) {
      exactFields(value, Set.of("indexType", "compression", "rowGroupMiB", "pageKiB", "maxFileMiB"));
      String index = choice(value, "indexType", Set.of("simple", "bloom"));
      String compression = choice(value, "compression", Set.of("none", "snappy", "gzip", "zstd"));
      int rowGroup = integer(value, "rowGroupMiB", 1, 64);
      int page = integer(value, "pageKiB", 4, 1024);
      int file = integer(value, "maxFileMiB", 1, 128);
      if (page > rowGroup * 1024 || rowGroup > file) throw invalid("Hudi page size must not exceed Row Group size or file target");
      return new Hudi(index, compression, rowGroup, page, file);
    }
    throw invalid("unsupported format");
  }

  static void exactFields(JsonNode value, Set<String> expected) {
    if (value == null || !value.isObject()) throw invalid("expected an options object");
    Set<String> names = new HashSet<>();
    value.fieldNames().forEachRemaining(names::add);
    if (!names.equals(expected)) throw invalid("missing or unexpected options fields");
  }

  private static int integer(JsonNode root, String key, int minimum, int maximum) {
    JsonNode value = root.get(key);
    if (!value.isIntegralNumber() || !value.canConvertToInt() || value.intValue() < minimum || value.intValue() > maximum) {
      throw invalid(key + " is outside its integer bounds");
    }
    return value.intValue();
  }

  private static String choice(JsonNode root, String key, Set<String> admitted) {
    JsonNode value = root.get(key);
    if (!value.isTextual() || !admitted.contains(value.textValue())) throw invalid(key + " is unsupported");
    return value.textValue();
  }

  private static double fraction(JsonNode root, String key, double minimum, double maximum) {
    JsonNode value = root.get(key);
    if (!value.isNumber() || !Double.isFinite(value.doubleValue()) || value.doubleValue() < minimum || value.doubleValue() > maximum) {
      throw invalid(key + " is outside its numeric bounds");
    }
    return value.doubleValue();
  }

  private static IllegalArgumentException invalid(String message) {
    return new IllegalArgumentException("Invalid generation options: " + message);
  }
}
