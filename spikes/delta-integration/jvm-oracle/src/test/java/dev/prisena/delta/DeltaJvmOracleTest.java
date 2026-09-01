package dev.prisena.delta;

import static org.apache.spark.sql.functions.col;
import static org.apache.spark.sql.functions.count;
import static org.apache.spark.sql.functions.length;
import static org.apache.spark.sql.functions.sum;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.io.IOException;
import java.io.InputStream;
import java.net.URISyntaxException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.List;
import java.util.stream.Collectors;
import org.apache.spark.sql.Dataset;
import org.apache.spark.sql.Row;
import org.apache.spark.sql.RowFactory;
import org.apache.spark.sql.SaveMode;
import org.apache.spark.sql.SparkSession;
import org.apache.spark.sql.types.DataTypes;
import org.apache.spark.sql.types.StructField;
import org.apache.spark.sql.types.StructType;
import org.junit.AfterClass;
import org.junit.BeforeClass;
import org.junit.Test;

/**
 * A result oracle deliberately outside Prisena's Cargo workspace and provider
 * family. Every read goes through the official Delta Lake JVM implementation.
 */
public final class DeltaJvmOracleTest {
  private static SparkSession spark;
  private static Path repositoryRoot;

  @BeforeClass
  public static void startSpark() throws IOException {
    repositoryRoot = Path.of("../../..").toRealPath();
    Path warehouse = Files.createTempDirectory("prisena-delta-jvm-warehouse-");
    spark =
        SparkSession.builder()
            .appName("prisena-delta-independent-oracle")
            .master("local[1]")
            .config("spark.ui.enabled", "false")
            .config("spark.ui.showConsoleProgress", "false")
            .config("spark.sql.shuffle.partitions", "1")
            .config("spark.sql.session.timeZone", "UTC")
            .config("spark.sql.warehouse.dir", warehouse.toUri().toString())
            .config("spark.sql.extensions", "io.delta.sql.DeltaSparkSessionExtension")
            .config(
                "spark.sql.catalog.spark_catalog",
                "org.apache.spark.sql.delta.catalog.DeltaCatalog")
            .getOrCreate();
    spark.sparkContext().setLogLevel("WARN");
  }

  @AfterClass
  public static void stopSpark() {
    if (spark != null) {
      spark.stop();
      SparkSession.clearActiveSession();
      SparkSession.clearDefaultSession();
    }
  }

  @Test
  public void pinnedOfficialJvmEngineIsIndependentFromTheRustProviderFamily() {
    assertEquals("17", System.getProperty("java.specification.version"));
    assertEquals("3.5.3", spark.version());
    Package deltaPackage = io.delta.tables.DeltaTable.class.getPackage();
    assertEquals("3.3.1", deltaPackage.getImplementationVersion());

    String classPath = System.getProperty("java.class.path", "");
    assertTrue(classPath.contains("delta-spark_2.12-3.3.1.jar"));
    assertTrue(classPath.contains("spark-sql_2.12-3.5.3.jar"));
    assertTrue(!classPath.contains("deltalake") && !classPath.contains("delta_kernel"));
  }

  @Test
  public void criticalOfficialArtifactsMatchTheFrozenMavenCentralBytes() throws Exception {
    assertEquals(
        "91562c604eeac59b9548865a4e93d4bf9e70762dd97894e6820395c2d941f710",
        codeSourceSha256(io.delta.tables.DeltaTable.class));
    assertEquals(
        "5c2fd58a6530a57a0ed67e21cff5f90e2a3148a9cb1d8aac61dc670c4c402357",
        codeSourceSha256(io.delta.storage.LogStore.class));
    assertEquals(
        "51966b573d7c4abb8762d1a85a29ae2e6b7670717ac1cbb93bdc6034988f4b3e",
        codeSourceSha256(SparkSession.class));
    assertEquals(
        "febb95a3f23aa1277aab0cd291419bd9c728eae196a0aa817d7d16d694f8def0",
        codeSourceSha256(org.apache.spark.SparkContext.class));
    assertEquals(
        "6a66e7beeec7d1c667b2c72cf75fa60c22b2fd8e18f4227bbac145e0d8968aa4",
        codeSourceSha256(org.apache.spark.sql.catalyst.TableIdentifier.class));
    assertEquals(
        "e51e6636c003359e106bea4ad99def70e613c290190c8c84f10f9560dd5b00ae",
        codeSourceSha256(scala.Option.class));
  }

  @Test
  public void exactVersionsApplyTheDeletionVectorAndMatchPrisenaRows() {
    Path table = fixture("table-with-dv-small");

    List<Integer> versionZero =
        readVersion(table, 0).orderBy("value").collectAsList().stream()
            .map(row -> row.getInt(0))
            .collect(Collectors.toList());
    assertEquals(Arrays.asList(0, 1, 2, 3, 4, 5, 6, 7, 8, 9), versionZero);

    Dataset<Row> versionOne = readVersion(table, 1);
    List<Integer> logicalRows =
        versionOne.orderBy("value").collectAsList().stream()
            .map(row -> row.getInt(0))
            .collect(Collectors.toList());
    assertEquals(Arrays.asList(1, 2, 3, 4, 5, 6, 7, 8), logicalRows);
    assertEquals(8L, versionOne.count());
    assertEquals(36L, scalarLong(versionOne.agg(sum("value"))));
  }

  @Test
  public void nameMappingUsesLogicalColumnsAndMatchesPrisenaPredicates() {
    Dataset<Row> table = readVersion(fixture("table_with_column_mapping"), 0);
    assertEquals(5L, table.count());
    assertEquals(
        Arrays.asList(
            "BME|Timothy Lamb",
            "BMS|Anthony Johnson",
            "BMS|Mr. Daniel Ferguson MD",
            "BMS|Nathan Bennett",
            "BMS|Stephanie Mcgrath"),
        canonicalRows(
            table.orderBy("Company Very Short", "Super Name"),
            "Company Very Short",
            "Super Name"));

    List<String> bmeRows =
        table
            .filter(col("Company Very Short").equalTo("BME"))
            .select("Super Name")
            .collectAsList()
            .stream()
            .map(row -> row.getString(0))
            .collect(Collectors.toList());
    assertEquals(List.of("Timothy Lamb"), bmeRows);
    assertEquals(
        12L,
        scalarLong(
            table
                .filter(col("Company Very Short").equalTo("BME"))
                .agg(sum(length(col("Super Name"))))));
    assertEquals(
        12L,
        scalarLong(
            table
                .filter(col("Super Name").equalTo("Timothy Lamb"))
                .agg(sum(length(col("Super Name"))))));
  }

  @Test
  public void exactChangeFeedAndCurrentSnapshotMatchPrisenaRows() {
    Path table = fixture("simple_table_with_cdc");
    List<String> currentRows =
        readVersion(table, 2).select("id", "name").collectAsList().stream()
            .map(row -> row.getInt(0) + ":" + row.getString(1))
            .collect(Collectors.toList());
    assertEquals(List.of("0:Mino"), currentRows);

    Dataset<Row> changes =
        spark
            .read()
            .format("delta")
            .option("readChangeFeed", "true")
            .option("startingVersion", "0")
            .option("endingVersion", "2")
            .load(table.toString())
            .select("id", "name", "_change_type", "_commit_version");
    List<String> rows =
        changes.collectAsList().stream()
            .map(
                row ->
                    row.getInt(0)
                        + ":"
                        + row.getString(1)
                        + ":"
                        + row.getString(2)
                        + ":"
                        + row.getLong(3))
            .sorted()
            .collect(Collectors.toList());
    assertEquals(
        Arrays.asList(
            "0:Mario:insert:1",
            "0:Mario:update_preimage:2",
            "0:Mino:update_postimage:2"),
        rows);
  }

  @Test
  public void officialWriterSchemaEvolutionMatchesPrisenaAtEveryVersion() throws IOException {
    Path table = Files.createTempDirectory("prisena-delta-schema-evolution-");

    writeRows(
        table,
        new StructType(new StructField[] {DataTypes.createStructField("id", DataTypes.IntegerType, false)}),
        List.of(RowFactory.create(1), RowFactory.create(2)),
        SaveMode.ErrorIfExists,
        false);
    writeRows(
        table,
        new StructType(
            new StructField[] {
              DataTypes.createStructField("id", DataTypes.IntegerType, false),
              DataTypes.createStructField("tag", DataTypes.StringType, true)
            }),
        List.of(RowFactory.create(3, "c"), RowFactory.create(4, "d")),
        SaveMode.Append,
        true);
    writeRows(
        table,
        new StructType(
            new StructField[] {
              DataTypes.createStructField("id", DataTypes.IntegerType, false),
              DataTypes.createStructField("tag", DataTypes.StringType, true),
              DataTypes.createStructField("score", DataTypes.IntegerType, true)
            }),
        List.of(RowFactory.create(5, "e", 50)),
        SaveMode.Append,
        true);

    Dataset<Row> versionZero = readVersion(table, 0);
    assertEquals(Arrays.asList("id"), Arrays.asList(versionZero.schema().fieldNames()));
    assertEquals(Arrays.asList("1", "2"), canonicalRows(versionZero.orderBy("id"), "id"));
    assertEquals(2L, versionZero.count());
    assertEquals(3L, scalarLong(versionZero.agg(sum("id"))));

    Dataset<Row> versionOne = readVersion(table, 1);
    assertEquals(
        Arrays.asList("id", "tag"), Arrays.asList(versionOne.schema().fieldNames()));
    assertEquals(
        Arrays.asList("1|<null>", "2|<null>", "3|c", "4|d"),
        canonicalRows(versionOne.orderBy("id"), "id", "tag"));
    assertEquals(4L, versionOne.count());
    assertEquals(2L, scalarLong(versionOne.agg(count("tag"))));

    Dataset<Row> versionTwo = readVersion(table, 2);
    assertEquals(
        Arrays.asList("id", "tag", "score"), Arrays.asList(versionTwo.schema().fieldNames()));
    assertEquals(
        Arrays.asList(
            "1|<null>|<null>",
            "2|<null>|<null>",
            "3|c|<null>",
            "4|d|<null>",
            "5|e|50"),
        canonicalRows(versionTwo.orderBy("id"), "id", "tag", "score"));
    assertEquals(5L, versionTwo.count());
    assertEquals(3L, scalarLong(versionTwo.agg(count("tag"))));
    assertEquals(50L, scalarLong(versionTwo.agg(sum("score"))));
  }

  @Test
  public void officialWriterIdAndNestedMappingMatchesPrisenaLogicalRows() throws IOException {
    Path table = Files.createTempDirectory("prisena-delta-id-nested-mapping-");
    String escapedPath = table.toString().replace("`", "``");
    spark.sql(
        "CREATE TABLE delta.`"
            + escapedPath
            + "` (id INT, profile STRUCT<name: STRING>) USING delta "
            + "TBLPROPERTIES ('delta.columnMapping.mode' = 'id')");
    spark.sql(
        "INSERT INTO delta.`"
            + escapedPath
            + "` VALUES (1, named_struct('name', 'Ada')), "
            + "(2, named_struct('name', 'Lin'))");

    Dataset<Row> versionOne = readVersion(table, 1);
    assertEquals(3L, scalarLong(versionOne.agg(sum("id"))));
    assertEquals(
        6L,
        scalarLong(versionOne.select(col("profile.name").alias("name")).agg(sum(length(col("name"))))));

    List<String> logicalRows =
        versionOne.select("id", "profile.name").orderBy("id").collectAsList().stream()
            .map(row -> row.getInt(0) + ":" + row.getString(1))
            .collect(Collectors.toList());
    assertEquals(Arrays.asList("1:Ada", "2:Lin"), logicalRows);
  }

  private static Path fixture(String name) {
    return repositoryRoot.resolve("test-data/delta").resolve(name);
  }

  private static Dataset<Row> readVersion(Path table, long version) {
    return spark
        .read()
        .format("delta")
        .option("versionAsOf", Long.toString(version))
        .load(table.toString());
  }

  private static long scalarLong(Dataset<Row> aggregate) {
    Row row = aggregate.head();
    Object value = row.get(0);
    if (!(value instanceof Number)) {
      throw new AssertionError("expected numeric aggregate, got " + value);
    }
    return ((Number) value).longValue();
  }

  private static List<String> canonicalRows(Dataset<Row> data, String... columns) {
    List<String> canonical = new ArrayList<>();
    for (Row row : data.select(columns[0], Arrays.copyOfRange(columns, 1, columns.length)).collectAsList()) {
      StringBuilder encoded = new StringBuilder();
      for (int index = 0; index < row.size(); index++) {
        if (index > 0) {
          encoded.append('|');
        }
        Object value = row.get(index);
        encoded.append(value == null ? "<null>" : value);
      }
      canonical.add(encoded.toString());
    }
    return canonical;
  }

  private static String codeSourceSha256(Class<?> type)
      throws IOException, NoSuchAlgorithmException, URISyntaxException {
    Path artifact =
        Path.of(type.getProtectionDomain().getCodeSource().getLocation().toURI()).toRealPath();
    MessageDigest digest = MessageDigest.getInstance("SHA-256");
    try (InputStream input = Files.newInputStream(artifact)) {
      byte[] buffer = new byte[16 * 1024];
      for (int read; (read = input.read(buffer)) != -1; ) {
        digest.update(buffer, 0, read);
      }
    }
    return HexFormat.of().formatHex(digest.digest());
  }

  private static void writeRows(
      Path table,
      StructType schema,
      List<Row> rows,
      SaveMode mode,
      boolean mergeSchema) {
    spark
        .createDataFrame(new ArrayList<>(rows), schema)
        .write()
        .format("delta")
        .mode(mode)
        .option("mergeSchema", Boolean.toString(mergeSchema))
        .save(table.toString());
  }
}
