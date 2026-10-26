package org.prisena.spike;

import org.apache.paimon.catalog.Catalog;
import org.apache.paimon.catalog.CatalogContext;
import org.apache.paimon.catalog.CatalogFactory;
import org.apache.paimon.catalog.Identifier;
import org.apache.paimon.data.BinaryString;
import org.apache.paimon.data.GenericRow;
import org.apache.paimon.data.InternalRow;
import org.apache.paimon.fs.Path;
import org.apache.paimon.disk.IOManager;
import org.apache.paimon.disk.IOManagerImpl;
import org.apache.paimon.reader.RecordReader;
import org.apache.paimon.schema.Schema;
import org.apache.paimon.table.Table;
import org.apache.paimon.table.sink.BatchTableCommit;
import org.apache.paimon.table.sink.BatchTableWrite;
import org.apache.paimon.table.sink.BatchWriteBuilder;
import org.apache.paimon.table.source.DataSplit;
import org.apache.paimon.table.source.ReadBuilder;
import org.apache.paimon.table.source.Split;
import org.apache.paimon.table.source.TableScan;
import org.apache.paimon.types.DataTypes;
import org.apache.paimon.types.RowKind;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;

/** Finite official Java writer and literal-row oracle; never application code. */
public final class PaimonFixtureMain {
    private static final List<String> observations = new ArrayList<>();
    private static java.nio.file.Path working;

    private static GenericRow row(int id, String value) {
        return GenericRow.of(id, BinaryString.fromString(value));
    }

    private static Table create(Catalog catalog, String name, boolean pk, boolean dv)
            throws Exception {
        Schema.Builder schema = Schema.newBuilder()
                .column("id", DataTypes.INT().notNull())
                .column("value", DataTypes.STRING())
                .option("file.format", "parquet")
                .option("file.compression", "uncompressed");
        if (pk) {
            schema.primaryKey("id")
                    .option("bucket", "1")
                    .option("merge-engine", "deduplicate");
        }
        if (dv) {
            schema.option("deletion-vectors.enabled", "true")
                    .option("lookup-wait", "true")
                    .option("lookup-compact", "radical");
        } else {
            // Preserve independent physical runs for the MOR oracle.
            schema.option("write-only", "true");
        }
        Identifier id = Identifier.create("fixture", name);
        catalog.createTable(id, schema.build(), false);
        return catalog.getTable(id);
    }

    private static void batch(Table table, GenericRow... rows) throws Exception {
        BatchWriteBuilder builder = table.newBatchWriteBuilder();
        try (IOManager io = new IOManagerImpl(working.toString());
                BatchTableWrite write = builder.newWrite().withIOManager(io);
                BatchTableCommit commit = builder.newCommit()) {
            for (GenericRow row : rows) {
                write.write(row);
            }
            commit.commit(write.prepareCommit());
        }
    }

    private static String quote(String text) {
        return "\"" + text.replace("\\", "\\\\").replace("\"", "\\\"") + "\"";
    }

    private static String jsonStrings(List<String> values) {
        return "[" + String.join(",", values.stream().map(PaimonFixtureMain::quote).toList()) + "]";
    }

    private static void assertRows(Table table, String name, int batch, String... expected)
            throws Exception {
        ReadBuilder builder = table.newReadBuilder();
        TableScan.Plan plan = builder.newScan().plan();
        List<String> actual = new ArrayList<>();
        try (RecordReader<InternalRow> reader =
                builder.newRead().executeFilter().createReader(plan)) {
            reader.forEachRemaining(row -> actual.add(
                    row.getInt(0) + ":" + (row.isNullAt(1) ? "<null>" : row.getString(1).toString())));
        }
        Collections.sort(actual);
        List<String> literal = new ArrayList<>(Arrays.asList(expected));
        Collections.sort(literal);
        if (!actual.equals(literal)) {
            throw new AssertionError(name + " batch " + batch + ": expected " + literal + ", actual " + actual);
        }
        long snapshotId = -1;
        long deletionCardinality = 0;
        int deletionFiles = 0;
        for (Split split : plan.splits()) {
            if (split instanceof DataSplit data) {
                snapshotId = Math.max(snapshotId, data.snapshotId());
                if (data.deletionFiles().isPresent()) {
                    for (var deletion : data.deletionFiles().get()) {
                        if (deletion != null) {
                            deletionFiles++;
                            if (deletion.cardinality() != null) {
                                deletionCardinality += deletion.cardinality();
                            }
                        }
                    }
                }
            }
        }
        observations.add("{\"table\":" + quote(name)
                + ",\"batch\":" + batch
                + ",\"snapshotIdFromSplits\":" + snapshotId
                + ",\"rows\":" + jsonStrings(actual)
                + ",\"literalExpected\":" + jsonStrings(literal)
                + ",\"deletionFiles\":" + deletionFiles
                + ",\"deletionCardinality\":" + deletionCardinality + "}");
        System.out.println("PASS " + name + " batch=" + batch + " snapshot=" + snapshotId
                + " rows=" + actual + " deletionFiles=" + deletionFiles
                + " deletionCardinality=" + deletionCardinality);
        if (name.equals("pk_dv") && batch >= 2 && deletionCardinality <= 0) {
            throw new AssertionError("DV oracle requires an actual nonempty deletion vector at batch " + batch);
        }
    }

    private static void primaryKey(Table table, String name) throws Exception {
        batch(table, row(1, "a"), row(2, "b"), row(3, "c"));
        assertRows(table, name, 1, "1:a", "2:b", "3:c");
        batch(table, row(2, "b2"), row(4, "d"));
        assertRows(table, name, 2, "1:a", "2:b2", "3:c", "4:d");
        batch(table, GenericRow.ofKind(RowKind.DELETE, 3, BinaryString.fromString("c")));
        assertRows(table, name, 3, "1:a", "2:b2", "4:d");
        // A fresh insert after a delete must not resurrect the obsolete value.
        batch(table, row(3, "c2"));
        assertRows(table, name, 4, "1:a", "2:b2", "3:c2", "4:d");
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) {
            throw new IllegalArgumentException("usage: PaimonFixtureMain <new-output-directory>");
        }
        java.nio.file.Path output = java.nio.file.Path.of(args[0]).toAbsolutePath();
        Files.createDirectory(output);
        working = Files.createDirectory(output.resolve("writer-scratch"));
        try {
            try (Catalog catalog = CatalogFactory.createCatalog(CatalogContext.create(
                    new Path(output.resolve("warehouse").toUri().toString())))) {
                catalog.createDatabase("fixture", false);
                Table append = create(catalog, "append", false, false);
                batch(append, row(1, "a"), row(2, "b"));
                assertRows(append, "append", 1, "1:a", "2:b");
                batch(append, row(2, "b"), row(3, "c"));
                assertRows(append, "append", 2, "1:a", "2:b", "2:b", "3:c");
                primaryKey(create(catalog, "pk_mor", true, false), "pk_mor");
                primaryKey(create(catalog, "pk_dv", true, true), "pk_dv");
            }
        } finally {
            Files.writeString(output.resolve("observations.json"),
                    "[\n" + String.join(",\n", observations) + "\n]\n", StandardCharsets.UTF_8);
        }
        Files.writeString(output.resolve("SUCCESS"), "10 literal-row checks and nonempty DV checks passed\n");
    }
}
