import org.apache.hadoop.conf.Configuration;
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
import org.apache.paimon.fs.FileIOLoader;
import org.apache.paimon.fs.local.LocalFileIO;
import org.apache.paimon.io.DataFileMeta;
import org.apache.paimon.manifest.FileEntry;
import org.apache.paimon.manifest.ManifestEntry;
import org.apache.paimon.options.Options;
import org.apache.paimon.reader.RecordReader;
import org.apache.paimon.schema.Schema;
import org.apache.paimon.schema.SchemaChange;
import org.apache.paimon.schema.TableSchema;
import org.apache.paimon.table.FileStoreTable;
import org.apache.paimon.table.FileStoreTableFactory;
import org.apache.paimon.table.sink.BatchTableCommit;
import org.apache.paimon.table.sink.BatchTableWrite;
import org.apache.paimon.table.sink.BatchWriteBuilder;
import org.apache.paimon.table.source.DataSplit;
import org.apache.paimon.table.source.ReadBuilder;
import org.apache.paimon.table.source.Split;
import org.apache.paimon.table.source.TableScan;
import org.apache.paimon.types.DataField;
import org.apache.paimon.types.DataTypes;
import org.apache.paimon.types.RowKind;
import org.apache.paimon.utils.JsonSerdeUtil;
import org.apache.paimon.utils.SerializationUtils;
import org.apache.paimon.shade.org.apache.parquet.ParquetReadOptions;
import org.apache.paimon.shade.org.apache.parquet.column.page.PageReadStore;
import org.apache.paimon.shade.org.apache.parquet.example.data.Group;
import org.apache.paimon.shade.org.apache.parquet.example.data.simple.convert.GroupRecordConverter;
import org.apache.paimon.shade.org.apache.parquet.hadoop.ParquetFileReader;
import org.apache.paimon.shade.org.apache.parquet.io.ColumnIOFactory;
import org.apache.paimon.shade.org.apache.parquet.schema.MessageType;
import org.apache.paimon.shade.org.apache.parquet.schema.Type;
import java.io.InputStream;
import java.net.URI;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.nio.charset.StandardCharsets;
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

/** Finite reference-only reader by default; explicit fresh writer uses public APIs in new /tmp. */
public final class PaimonLogicalReference {
    private static final long MIB = 1024 * 1024;
    private static Path output, warehouse, scratch;
    private static String mode;
    private static int inputRows, physicalRows;
    private static int rowCap() { return mode.equals("pk_widening") ? 16 : 64; }
    private static final List<Map<String,Object>> inputs = new ArrayList<>();
    private static final List<Map<String,Object>> schemas = new ArrayList<>();
    private static final List<Map<String,Object>> observations = new ArrayList<>();
    private static final Map<String,Map<String,Object>> physical = new LinkedHashMap<>();
    private static final List<Map<String,Object>> literalExpected = new ArrayList<>();
    private static final List<Long> selectedSnapshots = new ArrayList<>();
    private static Map<String,Object> map(Object... pairs) {
        Map<String,Object> result = new LinkedHashMap<>();
        for (int i=0;i<pairs.length;i+=2) result.put((String)pairs[i],pairs[i+1]);
        return result;
    }
    private static String sha(byte[] bytes) throws Exception {
        return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));
    }
    private static String fileSha(Path path) throws Exception {
        MessageDigest hash = MessageDigest.getInstance("SHA-256");
        try (InputStream input=Files.newInputStream(path,LinkOption.NOFOLLOW_LINKS)) {
            byte[] buffer=new byte[65536]; int size;
            while ((size=input.read(buffer))!=-1) hash.update(buffer,0,size);
        }
        return HexFormat.of().formatHex(hash.digest());
    }
    private static String classSha(Class<?> type) throws Exception {
        try (InputStream in=type.getResourceAsStream("/"+type.getName().replace('.','/')+".class")) {
            if(in==null) throw new IllegalStateException("missing API class");
            byte[] b=in.readNBytes(2*1024*1024+1);
            if(b.length>2*1024*1024) throw new IllegalStateException("API class bound");
            return sha(b);
        }
    }
    private static void writeJson(Path path,Object value) throws Exception {
        byte[] bytes=(JsonSerdeUtil.toJson(value)+"\n").getBytes(StandardCharsets.UTF_8);
        if(bytes.length>(mode.equals("pk_widening")?128:512)*1024) throw new IllegalStateException("report exceeds512KiB");
        Files.write(path,bytes,StandardOpenOption.CREATE_NEW,StandardOpenOption.WRITE,LinkOption.NOFOLLOW_LINKS);
    }
    private static String hex(BinaryRow row) throws Exception {
        return HexFormat.of().formatHex(SerializationUtils.serializeBinaryRow(row));
    }
    private static Path local(String value) throws Exception {
        URI uri=new org.apache.paimon.fs.Path(value).toUri();
        Path path=uri.getScheme()==null?Path.of(uri.getPath()):Path.of(uri);
        if(uri.getScheme()!=null&&!uri.getScheme().equals("file")) throw new IllegalStateException("file scheme only");
        path=path.toAbsolutePath().normalize();
        if(!path.startsWith(warehouse)||Files.isSymbolicLink(path)) throw new IllegalStateException("outside local warehouse");
        return path;
    }
    private static void caps() throws Exception {
        int files=0,dataFiles=0; long bytes=0;
        try(Stream<Path> walk=Files.walk(warehouse)) {
            var iterator=walk.iterator();int entries=0;
            while(iterator.hasNext()) {
                Path p=iterator.next();if(++entries>512)throw new IllegalStateException("warehouse entry bound");
                if(Files.isSymbolicLink(p)) throw new IllegalStateException("generated symlink refused");
                if(!Files.isRegularFile(p,LinkOption.NOFOLLOW_LINKS)) continue;
                long n=Files.size(p); if(n>MIB) throw new IllegalStateException("one file exceeds1MiB");
                bytes+=n;files++;if(p.toString().endsWith(".parquet")) dataFiles++;
            }
        }
        if(files>(mode.equals("pk_widening")?40:192)||dataFiles>(mode.equals("pk_widening")?8:64)||(files-dataFiles)>(mode.equals("pk_widening")?32:128)||bytes>(mode.equals("pk_widening")?4:16)*MIB||inputRows>rowCap()||physicalRows>rowCap())
            throw new IllegalStateException("finite warehouse/input/physical bound");
    }
    private static void checkIO(FileStoreTable table) {
        if(table.fileIO().getClass()!=LocalFileIO.class) throw new IllegalStateException("LocalFileIO required");
    }
    private static Schema.Builder ordinary() {
        return Schema.newBuilder().option("file.format","parquet")
            .option("file.compression","uncompressed").option("bucket","1")
            .option("merge-engine","deduplicate").option("write-only","true");
    }
    private static Object cell(InternalRow row,int index,DataField field) {
        if(row.isNullAt(index)) return null;
        return switch(field.type().getTypeRoot()) {
            case BOOLEAN -> row.getBoolean(index);
            case INTEGER -> row.getInt(index);
            case BIGINT -> row.getLong(index);
            case VARCHAR,CHAR -> row.getString(index).toString();
            default -> throw new IllegalStateException("finite logical scalar");
        };
    }
    private static Map<String,Object> schema(TableSchema schema,String stage) {
        List<Map<String,Object>> fields=new ArrayList<>();
        for(DataField f:schema.fields()) fields.add(map("id",f.id(),"name",f.name(),"type",f.type().asSQLString(),"nullable",f.type().isNullable()));
        return map("stage",stage,"schemaId",schema.id(),"version",schema.version(),"highestFieldId",schema.highestFieldId(),
            "fields",fields,"primaryKeys",schema.primaryKeys(),"partitionKeys",schema.partitionKeys(),
            "trimmedPrimaryKeys",schema.trimmedPrimaryKeys(),"bucketKeys",schema.bucketKeys(),"numBuckets",schema.numBuckets(),"options",schema.options());
    }
    private static void rememberSchema(FileStoreTable table,String stage) {
        checkIO(table);schemas.add(schema(table.schema(),stage));
    }
    private static void batch(FileStoreTable table,String stage,List<Map<String,Object>> values,RowKind... kinds) throws Exception {
        if(values.size()!=kinds.length||inputRows+values.size()>rowCap()) throw new IllegalStateException("input bound");
        inputRows+=values.size();
        BatchWriteBuilder builder=table.newBatchWriteBuilder();
        try(IOManager io=new IOManagerImpl(scratch.toString());BatchTableWrite write=builder.newWrite().withIOManager(io);BatchTableCommit commit=builder.newCommit()) {
            for(int r=0;r<values.size();r++) {
                Map<String,Object> plain=values.get(r);Object[] fields=new Object[table.schema().fields().size()];
                if(!plain.keySet().equals(new TreeSet<>(table.schema().fieldNames()))) throw new IllegalStateException("literal input arity/name mismatch");
                for(int c=0;c<fields.length;c++) {
                    Object v=plain.get(table.schema().fields().get(c).name());
                    fields[c]=v instanceof String?BinaryString.fromString((String)v):v;
                }
                inputs.add(map("stage",stage,"schemaId",table.schema().id(),"rowKind",kinds[r].name(),"values",plain));
                write.write(GenericRow.ofKind(kinds[r],fields));
            }
            commit.commit(write.prepareCommit());
        }
        caps();
    }
    private static String rowKey(Map<String,Object> row) { return String.valueOf(row.getOrDefault("p",""))+":"+row.get("id"); }
    private static List<Map<String,Object>> rows(Map<String,Object>... values) { return new ArrayList<>(Arrays.asList(values)); }
    private static RowKind[] inserts(int n) { RowKind[] kinds=new RowKind[n];Arrays.fill(kinds,RowKind.INSERT);return kinds; }
    private static Map<String,Object> file(BinaryRow partition,int bucket,DataFileMeta f) throws Exception {
        if(f.externalPath().isPresent()||f.firstRowId()!=null||f.writeCols()!=null||f.writeColsSequences()!=null||!f.extraFiles().isEmpty())
            throw new IllegalStateException("ordinary finite physical file required");
        return map("partitionHex",hex(partition),"bucket",bucket,"level",f.level(),"fileName",f.fileName(),"fileSize",f.fileSize(),"rowCount",f.rowCount(),
            "schemaId",f.schemaId(),"minSequenceNumber",f.minSequenceNumber(),"maxSequenceNumber",f.maxSequenceNumber(),"extraFiles",f.extraFiles(),
            "externalPath",f.externalPath().orElse(null),"embeddedIndexHex",f.embeddedIndex()==null?null:HexFormat.of().formatHex(f.embeddedIndex()),
            "fileSource",f.fileSource().map(Enum::name).orElse(null));
    }
    private static String identity(Map<String,Object> f) {
        return f.get("partitionHex")+":"+f.get("bucket")+":"+f.get("level")+":"+f.get("fileName");
    }
    private static Map<String,Object> physical(Path path) throws Exception {
        path=path.toRealPath(LinkOption.NOFOLLOW_LINKS);
        if(!path.startsWith(warehouse)||!Files.isRegularFile(path,LinkOption.NOFOLLOW_LINKS)||Files.size(path)>MIB) throw new IllegalStateException("physical bound");
        String key="warehouse/"+warehouse.relativize(path).toString();
        Map<String,Object> existing=physical.get(key);if(existing!=null)return existing;
        long size=Files.size(path);String before=fileSha(path);
        try(LocalFileIO io=LocalFileIO.create();ParquetFileReader reader=new ParquetFileReader(
                ParquetInputFile.fromPath(io,new org.apache.paimon.fs.Path(path.toUri().toString()),size),ParquetReadOptions.builder().build(),null)) {
            MessageType schema=reader.getFileMetaData().getSchema();
            if(schema.getFieldCount()>32||reader.getRecordCount()>rowCap())throw new IllegalStateException("physical shape bound");
            List<Map<String,Object>> fields=new ArrayList<>();
            for(Type f:schema.getFields()) {
                if(!f.isPrimitive())throw new IllegalStateException("flat physical fields required");
                fields.add(map("name",f.getName(),"id",f.getId()==null?null:f.getId().intValue(),"repetition",f.getRepetition().name(),
                    "physical",f.asPrimitiveType().getPrimitiveTypeName().name(),"logical",f.getLogicalTypeAnnotation()==null?null:f.getLogicalTypeAnnotation().toString()));
            }
            List<Map<String,Object>> rows=new ArrayList<>();PageReadStore next;
            while((next=reader.readNextRowGroup())!=null)try(PageReadStore pages=next) {
                if(pages.getRowCount()>rowCap()||physicalRows+pages.getRowCount()>rowCap())throw new IllegalStateException("physical rows bound");
                var records=new ColumnIOFactory().getColumnIO(schema).getRecordReader(pages,new GroupRecordConverter(schema));
                for(long n=0;n<pages.getRowCount();n++) {
                    Group row=records.read();Map<String,Object> values=new LinkedHashMap<>();
                    for(int c=0;c<schema.getFieldCount();c++) {
                        Object v=null;
                        if(row.getFieldRepetitionCount(c)>0)v=switch(schema.getType(c).asPrimitiveType().getPrimitiveTypeName()) {
                            case INT32 -> row.getInteger(c,0);case INT64 -> row.getLong(c,0);case BOOLEAN -> row.getBoolean(c,0);
                            case BINARY -> row.getBinary(c,0).toStringUsingUTF8();default -> throw new IllegalStateException("physical scalar");
                        };
                        values.put(schema.getFieldName(c),v);
                    }
                    rows.add(map("physicalFileOrdinal",rows.size(),"values",values));physicalRows++;
                }
            }
            if(!before.equals(fileSha(path))||Files.size(path)!=size)throw new IllegalStateException("physical source changed");
            Map<String,Object> result=map("path",key,"bytes",size,"sha256",before,"schemaText",schema.toString(),"fields",fields,"rows",rows);
            physical.put(key,result);return result;
        }
    }
    private static void observe(FileStoreTable original,String stage,List<Map<String,Object>> expected) throws Exception {
        observeSnapshot(original,original.latestSnapshot().orElseThrow().id(),stage,expected);
    }
    private static void observeSnapshot(FileStoreTable original,long snapshotId,String stage,List<Map<String,Object>> expected) throws Exception {
        checkIO(original);FileStoreTable table=original.copy(Map.of("scan.snapshot-id",Long.toString(snapshotId)));checkIO(table);
        Snapshot snapshot=table.snapshot(snapshotId);
        if(snapshot.id()!=snapshotId||table.schema().id()!=snapshot.schemaId()||snapshot.indexManifest()!=null)
            throw new IllegalStateException("selected Snapshot/schema/ordinary index binding");
        List<ManifestEntry> entries=new ArrayList<>();List<Map<String,Object>> manifests=new ArrayList<>();
        for(String role:List.of("base","delta")) {
            String list=role.equals("base")?snapshot.baseManifestList():snapshot.deltaManifestList();
            for(var mf:table.manifestListReader().read(list)) {
                List<ManifestEntry> records=table.manifestFileReader().read(mf.fileName());
                if(entries.size()+records.size()>128)throw new IllegalStateException("manifest entry cap");
                manifests.add(map("role",role,"list",list,"manifest",mf.fileName(),"decodedEntries",records.size()));entries.addAll(records);
            }
        }
        List<Map<String,Object>> active=new ArrayList<>();Set<String> activeKeys=new TreeSet<>();
        for(ManifestEntry e:FileEntry.mergeEntries(entries)) {
            Map<String,Object> f=file(e.partition(),e.bucket(),e.file());
            if(!activeKeys.add(identity(f)))throw new IllegalStateException("duplicate active identity");active.add(f);
        }
        ReadBuilder builder=table.newReadBuilder();TableScan.Plan plan=builder.newScan().plan();
        List<Map<String,Object>> splits=new ArrayList<>();Set<String> plannedKeys=new TreeSet<>();Set<Long> activeSchemas=new TreeSet<>();
        for(Split split:plan.splits()) {
            if(!(split instanceof DataSplit data)||data.snapshotId()!=snapshot.id()||data.bucket()!=0)throw new IllegalStateException("fixed local split binding");
            List<Map<String,Object>> files=new ArrayList<>();
            for(DataFileMeta f:data.dataFiles()) {
                Map<String,Object> item=file(data.partition(),data.bucket(),f);String key=identity(item);
                if(!plannedKeys.add(key))throw new IllegalStateException("duplicate planned identity");
                Path p=local(data.bucketPath()).resolve(f.fileName());Map<String,Object> raw=physical(p);
                item.put("physicalPath",raw.get("path"));files.add(item);activeSchemas.add(f.schemaId());
            }
            splits.add(map("partitionHex",hex(data.partition()),"bucket",data.bucket(),"bucketPath",data.bucketPath(),"totalBuckets",data.totalBuckets(),"dataFiles",files));
        }
        if(!activeKeys.equals(plannedKeys))throw new IllegalStateException("metadata/plan complete membership differs");
        List<Map<String,Object>> actual=new ArrayList<>();
        try(RecordReader<InternalRow> reader=builder.newRead().executeFilter().createReader(plan)) {
            reader.forEachRemaining(row->{
                if(actual.size()>=rowCap())throw new IllegalStateException("logical rows cap");
                Map<String,Object> values=new LinkedHashMap<>();
                for(int c=0;c<table.schema().fields().size();c++)values.put(table.schema().fields().get(c).name(),cell(row,c,table.schema().fields().get(c)));
                actual.add(values);
            });
        }
        actual.sort(Comparator.comparing(PaimonLogicalReference::rowKey));expected.sort(Comparator.comparing(PaimonLogicalReference::rowKey));
        boolean equal=JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.valueToTree(actual).equals(JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.valueToTree(expected));
        Map<String,Object> observation=map("stage",stage,"snapshotId",snapshot.id(),"schemaId",snapshot.schemaId(),"selectedSchema",schema(table.schema(),stage),
            "literalExpected",expected,"officialLogicalRows",actual,"literalRowsPassed",equal,"manifestOccurrences",manifests,
            "officialMetadataActiveFiles",active,"officialBatchSplits",splits,"activeDataSchemaIds",activeSchemas);
        observations.add(observation);selectedSnapshots.add(snapshot.id());literalExpected.add(map("stage",stage,"rows",expected));caps();
        if(!equal)throw new AssertionError("literal official rows differ at "+stage+" expected="+JsonSerdeUtil.toJson(expected)+" actual="+JsonSerdeUtil.toJson(actual));
        System.out.println("PASS "+mode+" stage="+stage+" Snapshot="+snapshot.id()+" Schema="+snapshot.schemaId()+" logicalRows="+actual.size()+" activeSchemas="+activeSchemas);
    }
    private static Map<String,Object> seq(int id,String payload,long version){return map("id",id,"payload",payload,"version",version);}
    private static void sequences(Catalog catalog,Identifier id) throws Exception {
        boolean asc=mode.equals("seq_asc");
        Schema schema=ordinary().column("id",DataTypes.INT().notNull()).column("payload",DataTypes.STRING())
            .column("version",DataTypes.BIGINT().notNull()).primaryKey("id")
            .option("sequence.field","version").option("sequence.field.sort-order",asc?"ascending":"descending").build();
        catalog.createTable(id,schema,false);FileStoreTable table=(FileStoreTable)catalog.getTable(id);rememberSchema(table,"S0");
        List<Map<String,Object>> first=rows(seq(1,"high10",10),seq(2,"same7-first",7),seq(3,"base10",10),seq(4,"negative",-1),
            seq(5,"min",Long.MIN_VALUE),seq(6,"max",Long.MAX_VALUE),seq(7,"same-min-first",Long.MIN_VALUE),seq(8,"base10",10));
        batch(table,"B1",first,inserts(first.size()));observe(table,"B1",new ArrayList<>(first));
        List<Map<String,Object>> second=rows(seq(1,"late9",9),seq(2,"same7-last",7),seq(3,null,11),seq(4,"zero",0),seq(5,"zero",0),
            seq(6,"low-min",Long.MIN_VALUE),seq(7,"same-min-last",Long.MIN_VALUE),seq(8,null,9));
        batch(table,"B2",second,RowKind.INSERT,RowKind.UPDATE_AFTER,RowKind.DELETE,RowKind.INSERT,RowKind.INSERT,RowKind.INSERT,RowKind.INSERT,RowKind.UPDATE_BEFORE);
        List<Map<String,Object>> expected=asc?rows(seq(1,"high10",10),seq(2,"same7-last",7),seq(4,"zero",0),seq(5,"zero",0),seq(6,"max",Long.MAX_VALUE),seq(7,"same-min-last",Long.MIN_VALUE),seq(8,"base10",10)):
            rows(seq(1,"late9",9),seq(2,"same7-last",7),seq(3,"base10",10),seq(4,"negative",-1),seq(5,"min",Long.MIN_VALUE),seq(6,"low-min",Long.MIN_VALUE),seq(7,"same-min-last",Long.MIN_VALUE));
        observe(table,"B2",expected);
        batch(table,"B3",rows(seq(3,"reinsert12",12)),RowKind.INSERT);
        List<Map<String,Object>> finalRows=new ArrayList<>(expected);if(asc)finalRows.add(seq(3,"reinsert12",12));observe(table,"B3",finalRows);
    }
    private static Map<String,Object> evo(String p,int id,String label,int quantity,String retired,boolean enabled){return map("p",p,"id",id,"label",label,"quantity",quantity,"retired",retired,"enabled",enabled);}
    private static Map<String,Object> e1(String p,int id,String label,int quantity,String retired,boolean enabled,String note){Map<String,Object> r=evo(p,id,label,quantity,retired,enabled);r.put("note",note);return r;}
    private static Map<String,Object> e2(String p,int id,String display,int quantity,String retired,boolean enabled,String note){return map("p",p,"id",id,"enabled",enabled,"display",display,"quantity",quantity,"retired",retired,"note",note);}
    private static Map<String,Object> e3(String p,int id,String display,int quantity,boolean enabled,String note){return map("p",p,"id",id,"enabled",enabled,"display",display,"quantity",quantity,"note",note);}
    private static void invariant(TableSchema before,TableSchema after,Map<String,String> renamed,Set<String> dropped,Set<String> added) {
        if(!before.primaryKeys().equals(after.primaryKeys())||!before.partitionKeys().equals(after.partitionKeys())||!before.bucketKeys().equals(after.bucketKeys())||before.numBuckets()!=after.numBuckets()||after.highestFieldId()<before.highestFieldId())
            throw new IllegalStateException("key/partition/bucket/highestId mutation");
        for(DataField f:before.fields()) {
            if(dropped.contains(f.name()))continue;
            String name=renamed.getOrDefault(f.name(),f.name());DataField next=after.nameToFieldMap().get(name);
            if(next==null||f.id()!=next.id()||!f.type().equals(next.type()))throw new IllegalStateException("stable field identity/type failed");
        }
        for(String name:added)if(before.idToFieldMap().containsKey(after.nameToFieldMap().get(name).id()))throw new IllegalStateException("new field reused existing ID");
    }
    private static FileStoreTable alter(Catalog catalog,Identifier id,FileStoreTable table,String stage,List<SchemaChange> changes,Map<String,String> renamed,Set<String>dropped,Set<String>added) throws Exception {
        TableSchema before=table.schema();catalog.alterTable(id,changes,false);FileStoreTable after=(FileStoreTable)catalog.getTable(id);
        invariant(before,after.schema(),renamed,dropped,added);rememberSchema(after,stage);return after;
    }
    private static void evolution(Catalog catalog,Identifier id) throws Exception {
        Schema initial=ordinary().column("p",DataTypes.STRING().notNull()).column("id",DataTypes.INT().notNull()).column("label",DataTypes.STRING())
            .column("quantity",DataTypes.INT()).column("retired",DataTypes.STRING()).column("enabled",DataTypes.BOOLEAN()).partitionKeys("p").primaryKey("p","id").build();
        catalog.createTable(id,initial,false);FileStoreTable table=(FileStoreTable)catalog.getTable(id);rememberSchema(table,"E0");int retiredId=table.schema().nameToFieldMap().get("retired").id();
        List<Map<String,Object>> e0=rows(evo("A",1,"alpha",Integer.MIN_VALUE,"old-A",false),evo("B",1,"beta",Integer.MAX_VALUE,"old-B",true));
        batch(table,"E0",e0,inserts(2));observe(table,"E0",new ArrayList<>(e0));
        table=alter(catalog,id,table,"E1",List.of(SchemaChange.addColumn("note",DataTypes.STRING())),Map.of(),Set.of(),Set.of("note"));
        batch(table,"E1",rows(e1("A",2,"gamma",7,"old-2",true,"N1")),RowKind.INSERT);
        observe(table,"E1",rows(e1("A",1,"alpha",Integer.MIN_VALUE,"old-A",false,null),e1("B",1,"beta",Integer.MAX_VALUE,"old-B",true,null),e1("A",2,"gamma",7,"old-2",true,"N1")));
        table=alter(catalog,id,table,"E2",List.of(SchemaChange.renameColumn("label","display"),SchemaChange.updateColumnPosition(SchemaChange.Move.after("enabled","id"))),Map.of("label","display"),Set.of(),Set.of());
        batch(table,"E2",rows(e2("A",3,"delta",8,"old-3",false,"N2")),RowKind.INSERT);
        observe(table,"E2",rows(e2("A",1,"alpha",Integer.MIN_VALUE,"old-A",false,null),e2("B",1,"beta",Integer.MAX_VALUE,"old-B",true,null),e2("A",2,"gamma",7,"old-2",true,"N1"),e2("A",3,"delta",8,"old-3",false,"N2")));
        table=alter(catalog,id,table,"E3",List.of(SchemaChange.dropColumn("retired")),Map.of(),Set.of("retired"),Set.of());
        batch(table,"E3",rows(e3("A",4,"epsilon",9,true,"N3")),RowKind.INSERT);
        observe(table,"E3",rows(e3("A",1,"alpha",Integer.MIN_VALUE,false,null),e3("B",1,"beta",Integer.MAX_VALUE,true,null),e3("A",2,"gamma",7,true,"N1"),e3("A",3,"delta",8,false,"N2"),e3("A",4,"epsilon",9,true,"N3")));
        table=alter(catalog,id,table,"E4",List.of(SchemaChange.addColumn("retired",DataTypes.STRING())),Map.of(),Set.of(),Set.of("retired"));
        if(table.schema().nameToFieldMap().get("retired").id()==retiredId)throw new IllegalStateException("dropped name resurrected ID");
        batch(table,"E4",rows(e2("A",5,"zeta",10,"new-5",true,"N4"),e2("A",1,"new-alpha",100,"new-A",false,null)),RowKind.INSERT,RowKind.UPDATE_AFTER);
        observe(table,"E4",rows(e2("A",1,"new-alpha",100,"new-A",false,null),e2("B",1,"beta",Integer.MAX_VALUE,null,true,null),e2("A",2,"gamma",7,null,true,"N1"),e2("A",3,"delta",8,null,false,"N2"),e2("A",4,"epsilon",9,null,true,"N3"),e2("A",5,"zeta",10,"new-5",true,"N4")));
        Map<String,Object> last=observations.get(observations.size()-1);
        if(((Set<?>)last.get("activeDataSchemaIds")).size()<2)throw new IllegalStateException("evolution requires active old+new file schemas");
    }
    private static Map<String,Object> quantity(int id,Object value) {return map("id",id,"quantity",value);}
    private static void widening(Catalog catalog,Identifier id) throws Exception {
        Schema initial=ordinary().column("id",DataTypes.INT().notNull()).column("quantity",DataTypes.INT()).primaryKey("id").build();
        catalog.createTable(id,initial,false);FileStoreTable table=(FileStoreTable)catalog.getTable(id);rememberSchema(table,"W0");
        TableSchema before=table.schema();int quantityId=before.nameToFieldMap().get("quantity").id();
        List<Map<String,Object>> first=rows(quantity(1,Integer.MIN_VALUE),quantity(2,Integer.MAX_VALUE),quantity(3,null));
        batch(table,"W0",first,inserts(3));observe(table,"W0",new ArrayList<>(first));
        catalog.alterTable(id,List.of(SchemaChange.updateColumnType("quantity",DataTypes.BIGINT())),false);
        table=(FileStoreTable)catalog.getTable(id);TableSchema after=table.schema();
        DataField oldQuantity=before.nameToFieldMap().get("quantity"),newQuantity=after.nameToFieldMap().get("quantity");
        if(quantityId!=newQuantity.id()||!oldQuantity.type().isNullable()||!newQuantity.type().isNullable()
                ||oldQuantity.type().getTypeRoot()!=org.apache.paimon.types.DataTypeRoot.INTEGER
                ||newQuantity.type().getTypeRoot()!=org.apache.paimon.types.DataTypeRoot.BIGINT
                ||before.nameToFieldMap().get("id").id()!=after.nameToFieldMap().get("id").id()
                ||!before.nameToFieldMap().get("id").type().equals(after.nameToFieldMap().get("id").type())
                ||!before.primaryKeys().equals(after.primaryKeys())||!before.partitionKeys().equals(after.partitionKeys())
                ||!before.bucketKeys().equals(after.bucketKeys())||before.numBuckets()!=after.numBuckets()
                ||after.highestFieldId()<before.highestFieldId())throw new IllegalStateException("lossless widening identity invariant");
        rememberSchema(table,"W1");
        List<Map<String,Object>> second=rows(quantity(1,1L<<40),quantity(4,Long.MAX_VALUE));
        batch(table,"W1",second,RowKind.UPDATE_AFTER,RowKind.INSERT);
        observe(table,"W1",rows(quantity(1,1L<<40),quantity(2,(long)Integer.MAX_VALUE),quantity(3,null),quantity(4,Long.MAX_VALUE)));
        Map<String,Object> last=observations.get(observations.size()-1);
        if(((Set<?>)last.get("activeDataSchemaIds")).size()!=2)throw new IllegalStateException("widening requires active old+new schemas");
    }
    private static Path realDirectory(Path path) throws Exception {
        path=path.toAbsolutePath().normalize();
        Path current=path.getRoot();
        for(Path part:path) { current=current.resolve(part);if(Files.isSymbolicLink(current)||!Files.isDirectory(current,LinkOption.NOFOLLOW_LINKS))throw new IllegalArgumentException("ordinary directory components required"); }
        return path.toRealPath(LinkOption.NOFOLLOW_LINKS);
    }
    public static void main(String[] args) throws Exception {
        if(args.length!=5||!Set.of("replay","fresh-writer").contains(args[0])||!Set.of("seq_asc","seq_desc","pk_evolution","pk_widening").contains(args[1]))throw new IllegalArgumentException("action mode new-output copied-source expectations");
        String action=args[0];mode=args[1];Path requested=Path.of(args[2]).toAbsolutePath().normalize();
        Path temporary=Path.of("/tmp").toRealPath();Path parent=realDirectory(requested.getParent());
        if(!parent.startsWith(temporary)||Files.exists(requested,LinkOption.NOFOLLOW_LINKS))throw new IllegalArgumentException("new exclusive temporary table output required");
        output=Files.createDirectory(parent.resolve(requested.getFileName()));
        warehouse=Files.createDirectory(output.resolve("warehouse"));scratch=Files.createDirectory(output.resolve("scratch"));
        // Replay receives a copied tree from the Python driver in sibling input/;
        // input is immutable and separate from all report/scratch locations.
        Path source=Path.of(args[3]).toRealPath(LinkOption.NOFOLLOW_LINKS);
        if(!source.getParent().equals(parent)||Files.isSymbolicLink(source)||Files.size(source)>MIB)throw new IllegalArgumentException("copied source inside exclusive run only");
        String sourceHash=fileSha(source);boolean success=false;String failure=null;
        Map<String,Object> classes=new LinkedHashMap<>();
        for(Class<?> type:List.of(PaimonLogicalReference.class,FileStoreTableFactory.class,CatalogFactory.class,CatalogContext.class,LocalFileIO.class,SchemaChange.class,TableSchema.class,ParquetFileReader.class,FileStoreTable.class))classes.put(type.getName(),classSha(type));
        try {
            if(action.equals("replay")) {
                warehouse=realDirectory(parent.resolve("input").resolve(mode).resolve("warehouse"));
                Path tablePath=realDirectory(warehouse.resolve("fixture.db").resolve(mode));
                Path expectedPath=Path.of(args[4]).toRealPath(LinkOption.NOFOLLOW_LINKS);
                if(!expectedPath.getParent().equals(parent)||Files.size(expectedPath)>512*1024)throw new IllegalArgumentException("copied bounded expectations required");
                var expectation=JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(Files.readAllBytes(expectedPath)).get("tables").get(mode);
                if(expectation==null||expectation.get("observations").size()>8)throw new IllegalStateException("finite selected observations");
                try(LocalFileIO io=LocalFileIO.create()) {
                    FileStoreTable table=FileStoreTableFactory.create(io,new org.apache.paimon.fs.Path(tablePath.toUri().toString()));
                    if(!local(table.location().toString()).equals(tablePath))throw new IllegalStateException("explicit copied table path required");
                    for(var observation:expectation.get("observations")) {
                        List<Map<String,Object>> expected=new ArrayList<>();
                        var selected=table.copy(Map.of("scan.snapshot-id",Long.toString(observation.get("snapshotId").longValue())));
                        for(var row:observation.get("literalExpected")) {
                            if(!row.isObject()||row.size()!=selected.schema().fields().size())throw new IllegalStateException("literal typed arity");
                            Map<String,Object> values=new LinkedHashMap<>();
                            for(DataField field:selected.schema().fields()) {
                                var value=row.get(field.name());if(value==null)throw new IllegalStateException("literal field missing");
                                Object typed=null;
                                if(!value.isNull())typed=switch(field.type().getTypeRoot()) {
                                    case INTEGER -> {if(!value.isIntegralNumber()||!value.canConvertToInt())throw new IllegalStateException("literal INT");yield value.intValue();}
                                    case BIGINT -> {if(!value.isIntegralNumber()||!value.canConvertToLong())throw new IllegalStateException("literal BIGINT");yield value.longValue();}
                                    case BOOLEAN -> {if(!value.isBoolean())throw new IllegalStateException("literal BOOLEAN");yield value.booleanValue();}
                                    case VARCHAR,CHAR -> {if(!value.isTextual())throw new IllegalStateException("literal STRING");yield value.textValue();}
                                    default -> throw new IllegalStateException("literal scalar type");
                                };
                                values.put(field.name(),typed);
                            }
                            expected.add(values);
                        }
                        observeSnapshot(table,observation.get("snapshotId").longValue(),observation.get("stage").textValue(),expected);
                    }
                }
            } else {
                final Path confined=warehouse;
                FileIOLoader loader=new FileIOLoader(){public String getScheme(){return "file";}public FileIO load(org.apache.paimon.fs.Path p){
                    URI u=p.toUri();if(!"file".equals(u.getScheme())||!Path.of(u).toAbsolutePath().normalize().startsWith(confined))throw new IllegalArgumentException("file temporary warehouse only");return LocalFileIO.create();}};
                CatalogContext context=CatalogContext.create(Options.fromMap(Map.of("warehouse",warehouse.toUri().toString(),"metastore","filesystem")),new Configuration(false),loader,loader);
                try(Catalog catalog=CatalogFactory.createCatalog(context)) {
                    catalog.createDatabase("fixture",false);Identifier id=Identifier.create("fixture",mode);
                    classes.put(catalog.getClass().getName(),classSha(catalog.getClass()));
                    if(mode.equals("pk_evolution"))evolution(catalog,id);else if(mode.equals("pk_widening"))widening(catalog,id);else sequences(catalog,id);
                }
            }
            caps();success=true;
        } catch(Exception|AssertionError ex) {failure=ex.getClass().getName()+": "+ex.getMessage();throw ex;}
        finally {
            if(!sourceHash.equals(fileSha(source)))throw new IllegalStateException("helper source changed");
            writeJson(output.resolve("report.json"),map("scope","Official 2.1 reference only; no native/PW/source-to-JAR/adoption claim", "action",action,
                "mode",mode,"status",success?"passed":"failed","failure",failure,"sourceSha256",sourceHash,"loadedClassSha256",classSha(PaimonLogicalReference.class),
                "apiClassSha256",classes,"javaVersion",System.getProperty("java.runtime.version"),"javaVendor",System.getProperty("java.vendor"),
                "physicalRows",physicalRows,"inputEvents",inputs,"schemaHistory",schemas,"selectedSnapshots",selectedSnapshots,"observations",observations,"physicalFiles",new ArrayList<>(physical.values())));
        }
    }
}
