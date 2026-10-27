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

import org.apache.paimon.deletionvectors.BitmapDeletionVector;
import org.apache.paimon.deletionvectors.DeletionVector;
import org.apache.paimon.deletionvectors.DeletionVectorsIndexFile;
import org.apache.paimon.index.IndexFileMeta;
import org.apache.paimon.index.DeletionVectorMeta;
import org.apache.paimon.manifest.IndexManifestEntry;
import org.apache.paimon.io.DataIncrement;
import org.apache.paimon.io.CompactIncrement;
import org.apache.paimon.table.sink.CommitMessageImpl;
import org.apache.paimon.table.source.DeletionFile;
import org.apache.paimon.predicate.PredicateBuilder;
import java.io.ByteArrayInputStream;
import java.io.DataInputStream;
import java.nio.ByteBuffer;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.HashMap;
import java.util.zip.CRC32;
/** Fresh finite official write/read oracle. No application/native/source-to-JAR authority. */
public final class PaimonRowKindsReference {
    private static final long MIB=1024*1024;
    private static Path output,warehouse,scratch;
    private static int inputRows,physicalRows;
    private static int rowCap(){return 64;}
    private static final List<Map<String,Object>> inputs=new ArrayList<>();
    private static final List<Map<String,Object>> actions=new ArrayList<>();
    private static final List<Map<String,Object>> observations=new ArrayList<>();
    private static final List<Map<String,Object>> filterObservations=new ArrayList<>();
    private static final Map<String,Map<String,Object>> physical=new LinkedHashMap<>();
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
            List<Map<String,Object>> codecs=new ArrayList<>();
            for(var group:reader.getRowGroups()) for(var column:group.getColumns())
                codecs.add(map("rowGroupRows",group.getRowCount(),"column",column.getPath().toDotString(),"codec",column.getCodec().name(),"compressedBytes",column.getTotalSize()));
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
            Map<String,Object> result=map("path",key,"bytes",size,"sha256",before,"schemaText",schema.toString(),"fields",fields,"columnCodecs",codecs,"actualPhysicalRows",rows.size(),"rows",rows);
            physical.put(key,result);return result;
        }
    }

    private static void writeJson(Path path,Object value) throws Exception {
        byte[] b=(JsonSerdeUtil.toJson(value)+"\n").getBytes(StandardCharsets.UTF_8);
        if(b.length>2*MIB)throw new IllegalStateException("JSON cap");
        Files.write(path,b,StandardOpenOption.CREATE_NEW,StandardOpenOption.WRITE,LinkOption.NOFOLLOW_LINKS);
    }
    private static void caps() throws Exception {
        long bytes=0;int files=0,data=0,entries=0;
        try(Stream<Path> walk=Files.walk(warehouse)) {
            var it=walk.iterator();while(it.hasNext()) {
                Path p=it.next();if(++entries>512||Files.isSymbolicLink(p))throw new IllegalStateException("warehouse entries/link");
                if(Files.isRegularFile(p,LinkOption.NOFOLLOW_LINKS)) {
                    long size=Files.size(p);if(size>MIB)throw new IllegalStateException("member1MiB");
                    bytes+=size;files++;if(p.toString().endsWith(".parquet"))data++;
                }
            }
        }
        if(bytes>16*MIB||data>16||files-data>128||inputRows>32||physicalRows>64)
            throw new IllegalStateException("aggregate warehouse/physical/input cap");
    }
    private static Schema.Builder definition(boolean dv) {
        Schema.Builder s=Schema.newBuilder().column("id",DataTypes.INT().notNull()).column("value",DataTypes.STRING())
            .primaryKey("id").option("file.format","parquet").option("file.compression","uncompressed")
            .option("bucket","1").option("merge-engine","deduplicate");
        if(dv)s.option("deletion-vectors.enabled","true").option("lookup-wait","true").option("lookup-compact","radical");
        else s.option("write-only","true");
        return s;
    }
    private static FileStoreTable create(Catalog c,String name,boolean dv) throws Exception {
        Identifier id=Identifier.create("fixture",name);c.createTable(id,definition(dv).build(),false);
        FileStoreTable table=(FileStoreTable)c.getTable(id);checkIO(table);
        Path schema=local(table.location().toString()).resolve("schema/schema-0");
        var stored=JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(Files.readAllBytes(schema));
        var wanted=JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.valueToTree(definition(dv).build().options());
        if(!stored.get("options").equals(wanted))throw new IllegalStateException("exact stored5/7 options");
        return table;
    }
    private static String identity(Map<String,Object> f) {
        return JsonSerdeUtil.toJson(map("partitionHex",f.get("partitionHex"),"bucket",f.get("bucket"),"level",f.get("level"),
            "fileName",f.get("fileName"),"extraFiles",f.get("extraFiles"),"embeddedIndexHex",f.get("embeddedIndexHex"),"externalPath",f.get("externalPath")));
    }
    private static List<ManifestEntry> active(FileStoreTable table,Snapshot snapshot,List<Map<String,Object>> manifests) throws Exception {
        List<ManifestEntry> entries=new ArrayList<>();
        for(String role:List.of("base","delta")) {
            String list=role.equals("base")?snapshot.baseManifestList():snapshot.deltaManifestList();
            for(var mf:table.manifestListReader().read(list)) {
                var records=table.manifestFileReader().read(mf.fileName());
                if(entries.size()+records.size()>128)throw new IllegalStateException("manifest record cap");
                manifests.add(map("role",role,"list",list,"manifest",mf.fileName(),"entries",records.size()));entries.addAll(records);
            }
        }
        return new ArrayList<>(FileEntry.mergeEntries(entries));
    }
    private static List<Map<String,Object>> read(ReadBuilder b) throws Exception {
        TableScan.Plan p=b.newScan().plan();List<Map<String,Object>> actual=new ArrayList<>();
        try(RecordReader<InternalRow> reader=b.newRead().executeFilter().createReader(p)) {
            reader.forEachRemaining(row->{if(actual.size()>=64)throw new IllegalStateException("logical cap");actual.add(map("id",row.getInt(0),"value",row.isNullAt(1)?null:row.getString(1).toString()));});
        }
        actual.sort(Comparator.comparing(PaimonRowKindsReference::rowKey));return actual;
    }
    private static boolean same(Object a,Object b) {return JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.valueToTree(a).equals(JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.valueToTree(b));}
    private static String name(String n,String prefix) {
        if(n.length()>255||!n.startsWith(prefix)||n.contains("/")||n.contains("\\")||n.equals(".")||n.equals(".."))throw new IllegalStateException("basename");return n;
    }
    private static Map<String,Object> dv(FileStoreTable table,IndexManifestEntry entry,Map<String,Map<String,Object>> measured) throws Exception {
        IndexFileMeta meta=entry.indexFile();if(!meta.indexType().equals("DELETION_VECTORS")||meta.externalPath()!=null||meta.globalIndexMeta()!=null||meta.dvRanges()==null)throw new IllegalStateException("finite index profile");
        DeletionVectorsIndexFile index=table.store().newIndexFileHandler().dvIndex(entry.partition(),entry.bucket());
        if(index.bitmap64())throw new IllegalStateException("Bitmap32 required");
        Path path=local(index.path(meta).toString());byte[] bytes=Files.readAllBytes(path);
        if(bytes.length<1||bytes.length>MIB||bytes[0]!=1||bytes.length!=meta.fileSize())throw new IllegalStateException("DV extent/version");
        String before=fileSha(path);Map<String,DeletionVector> vectors=index.readAllDeletionVectors(meta);List<Map<String,Object>> ranges=new ArrayList<>();
        for(var e:meta.dvRanges().entrySet()) {
            DeletionVectorMeta r=e.getValue();if(r==null||r.offset()<1||r.length()<4||r.length()>65551||r.offset()+(long)r.length()+8>bytes.length)throw new IllegalStateException("DV range extent");
            String target=name(e.getKey(),"data-");Map<String,Object> raw=measured.get(target);
            if(raw==null)raw=physical(local(table.location().toString()).resolve("bucket-0").resolve(target));
            long actual=((Number)raw.get("actualPhysicalRows")).longValue();if(actual>64)throw new IllegalStateException("DV actual rows");
            ByteBuffer frame=ByteBuffer.wrap(bytes,r.offset(),r.length()+8).slice();int body=frame.getInt();int magic=frame.getInt();
            if(body!=r.length()||magic!=BitmapDeletionVector.MAGIC_NUMBER)throw new IllegalStateException("DV body/magic");
            CRC32 crc=new CRC32();crc.update(bytes,r.offset()+4,r.length());long expected=Integer.toUnsignedLong(ByteBuffer.wrap(bytes,r.offset()+4+r.length(),4).getInt());
            if(crc.getValue()!=expected)throw new IllegalStateException("DV CRC");
            DeletionVector vector=vectors.get(target);if(!(vector instanceof BitmapDeletionVector))throw new IllegalStateException("official Bitmap32 read");
            List<Long> positions=new ArrayList<>();vector.forEachDeletedPosition(p->{if(positions.size()>=64||p<0||p>=actual)throw new IllegalStateException("DV actual ordinal bound");positions.add(p);});
            List<Map<String,Object>> probes=new ArrayList<>();boolean all=actual>0;
            for(long ordinal=0;ordinal<actual;ordinal++){boolean deleted=vector.isDeleted(ordinal);all&=deleted;probes.add(map("physicalOrdinal",ordinal,"deleted",deleted));}
            if(vector.getCardinality()!=positions.size()||r.cardinality()==null||r.cardinality()!=vector.getCardinality())throw new IllegalStateException("DV actual cardinality");
            ranges.add(map("target",target,"offset",r.offset(),"declaredBodyBytes",r.length(),"actualFullSpanBytes",r.length()+8,"declaredCardinality",r.cardinality(),"officialReadCardinality",vector.getCardinality(),"actualPhysicalRows",actual,"deletedOrdinals",positions,"membership",probes,"allPhysicalRowsDeleted",all,"targetActive",measured.containsKey(target),"crc32",crc.getValue(),"crcPassed",true,"frameHex",HexFormat.of().formatHex(java.util.Arrays.copyOfRange(bytes,r.offset(),r.offset()+r.length()+8))));
        }
        if(!before.equals(fileSha(path)))throw new IllegalStateException("DV source changed");
        return map("kind",entry.kind().name(),"partitionHex",hex(entry.partition()),"bucket",entry.bucket(),"indexType",meta.indexType(),"fileName",meta.fileName(),"fileSize",meta.fileSize(),"declaredRangeCount",meta.rowCount(),"rawSha256",before,"actualVersion",bytes[0],"ranges",ranges);
    }
    private static void observe(FileStoreTable original,String stage,long snapshotId,List<Map<String,Object>> expected,boolean latest) throws Exception {
        checkIO(original);FileStoreTable table=original.copy(Map.of("scan.snapshot-id",Long.toString(snapshotId)));checkIO(table);Snapshot s=table.snapshot(snapshotId);
        if(s.id()!=snapshotId||s.id()<1||table.schema().id()!=s.schemaId())throw new IllegalStateException("actual Some Snapshot binding");
        List<Map<String,Object>> manifests=new ArrayList<>();var entries=active(table,s,manifests);List<Map<String,Object>> active=new ArrayList<>();Set<String> activeKeys=new TreeSet<>();Map<String,Map<String,Object>> measured=new HashMap<>();boolean level0=false;
        for(var e:entries) {
            if(e.bucket()!=0||e.totalBuckets()!=1)throw new IllegalStateException("fixed bucket");
            Map<String,Object> f=file(e.partition(),e.bucket(),e.file());if(!activeKeys.add(identity(f)))throw new IllegalStateException("active identity");
            Map<String,Object> raw=physical(local(table.location().toString()).resolve("bucket-0").resolve(name(e.file().fileName(),"data-")));measured.put(e.file().fileName(),raw);
            f.put("actualPhysicalRows",raw.get("actualPhysicalRows"));f.put("physicalPath",raw.get("path"));active.add(f);level0|=e.file().level()==0;
        }
        List<Map<String,Object>> indexes=new ArrayList<>();
        if(s.indexManifest()!=null)for(var e:table.indexManifestFileReader().read(s.indexManifest())){if(indexes.size()>=16)throw new IllegalStateException("index count");indexes.add(dv(table,e,measured));}
        ReadBuilder b=table.newReadBuilder();TableScan.Plan plan=b.newScan().plan();List<Map<String,Object>> splits=new ArrayList<>();Set<String> planKeys=new TreeSet<>();
        for(Split split:plan.splits()) {
            if(!(split instanceof DataSplit data)||data.snapshotId()!=s.id()||data.bucket()!=0)throw new IllegalStateException("official split binding");
            List<Map<String,Object>> files=new ArrayList<>();List<DeletionFile> deletion=data.deletionFiles().orElse(null);
            if(deletion!=null&&deletion.size()!=data.dataFiles().size())throw new IllegalStateException("deletion arity");
            for(int i=0;i<data.dataFiles().size();i++) {
                var f=data.dataFiles().get(i);Map<String,Object> item=file(data.partition(),data.bucket(),f);planKeys.add(identity(item));DeletionFile d=deletion==null?null:deletion.get(i);
                item.put("deletionFile",d==null?null:map("path",d.path(),"offset",d.offset(),"length",d.length(),"cardinality",d.cardinality()));files.add(item);
            }
            splits.add(map("snapshotId",data.snapshotId(),"bucketPath",data.bucketPath(),"dataFiles",files,"declaredPhysicalRowCount",data.rowCount()));
        }
        List<Map<String,Object>> actual=new ArrayList<>();
        try(RecordReader<InternalRow> reader=b.newRead().executeFilter().createReader(plan)) {
            reader.forEachRemaining(row->{if(actual.size()>=64)throw new IllegalStateException("logical rows cap");actual.add(map("id",row.getInt(0),"value",row.isNullAt(1)?null:row.getString(1).toString()));});
        }
        actual.sort(Comparator.comparing(PaimonRowKindsReference::rowKey));if(expected!=null)expected.sort(Comparator.comparing(PaimonRowKindsReference::rowKey));
        boolean match=expected==null||same(actual,expected);Set<String> metadataOnly=new TreeSet<>(activeKeys);metadataOnly.removeAll(planKeys);Set<String> planOnly=new TreeSet<>(planKeys);planOnly.removeAll(activeKeys);
        Map<String,Object> o=map("table",original.name(),"stage",stage,"selection",latest?"LATEST_AFTER_COMPLETED_ACTION":"INTERMEDIATE_OBSERVATION_NOT_ASSIGNED_LITERAL","snapshotId",s.id(),"snapshotVersion",s.version(),"snapshotCommitKind",s.commitKind().name(),"schemaId",s.schemaId(),"selectedReaderSchema",schema(table.schema(),stage),"sourceSnapshot",JsonSerdeUtil.OBJECT_MAPPER_INSTANCE.readTree(s.toJson()),"literalExpected",expected,"literalRowsPassed",expected==null?null:match,"officialDefaultBatchLogicalRows",actual,"activeFileCount",active.size(),"anyActiveLevel0",level0,"manifestOccurrences",manifests,"officialMetadataActiveFiles",active,"officialBatchSplits",splits,"metadataActiveNotSelectedByPlan",metadataOnly,"planIdentitiesNotInMetadataActive",planOnly,"selectedIndexManifest",s.indexManifest(),"indexEntries",indexes);
        observations.add(o);caps();
        System.out.println("OBSERVE "+original.name()+" "+stage+" snapshot="+s.id()+" active="+active.size()+" defaultRows="+actual.size()+" latest="+latest+" expected="+(expected==null?"unassigned":expected.size()));
        if(!match)throw new AssertionError("literal default reader rows differ: "+JsonSerdeUtil.toJson(o));
    }
    private static long latest(FileStoreTable table) {Long n=table.snapshotManager().latestSnapshotIdFromFileSystem();return n==null?0:n;}
    private static void after(FileStoreTable table,String stage,long before,List<Map<String,Object>> expected) throws Exception {
        long last=latest(table);if(last<1)throw new IllegalStateException("writer did not publish Some Snapshot");
        var ids=table.snapshotManager().snapshotIdStream().sorted().toList();if(ids.size()>16)throw new IllegalStateException("Snapshot cap");
        List<Long> fresh=new ArrayList<>();for(long id:ids)if(id>before){fresh.add(id);observe(table,stage,id,id==last?new ArrayList<>(expected):null,id==last);}
        if(fresh.isEmpty())observe(table,stage+"_NO_NEW_SNAPSHOT",last,new ArrayList<>(expected),true);
        actions.add(map("table",table.name(),"stage",stage,"previousLatest",before==0?null:before,"actualLatest",last,"newSnapshotIds",fresh));
    }
    private static Map<String,Object> value(int id,String value){return map("id",id,"value",value);}
    private static void filters(FileStoreTable table) throws Exception {
        for(String value:List.of("b","revived")) {
            ReadBuilder b=table.newReadBuilder().withFilter(new PredicateBuilder(table.rowType()).equal(1,BinaryString.fromString(value)));
            List<Map<String,Object>> actual=read(b);List<Map<String,Object>> expected=value.equals("revived")?rows(value(2,"revived")):rows();
            boolean match=same(actual,expected);filterObservations.add(map("table",table.name(),"afterSnapshotId",latest(table),"publicFilter","value = '"+value+"'","literalExpected",expected,"officialFilteredRows",actual,"passed",match));
            if(!match)throw new AssertionError("postmerge value filter");
        }
    }
    private static void natural(Catalog catalog,String tableName,boolean dv) throws Exception {
        FileStoreTable t=create(catalog,tableName,dv);List<Map<String,Object>> first=rows(value(1,"a"),value(2,"b"));
        long n=latest(t);batch(t,"INSERT",first,inserts(2));after(t,"INSERT",n,first);
        n=latest(t);batch(t,"DELETE_ALL",first,RowKind.DELETE,RowKind.DELETE);after(t,"DELETE_ALL",n,rows());
        n=latest(t);String failure=null;int messages=-1;
        BatchWriteBuilder builder=t.newBatchWriteBuilder();
        try(IOManager io=new IOManagerImpl(scratch.toString());BatchTableWrite write=builder.newWrite().withIOManager(io);BatchTableCommit commit=builder.newCommit()) {
            BinaryRow partition=write.getPartition(GenericRow.of(1,BinaryString.fromString("a")));write.compact(partition,0,true);
            var ready=write.prepareCommit();messages=ready.size();commit.commit(ready);
        } catch(Exception ex) {failure=ex.getClass().getName()+": "+ex.getMessage();if(failure.length()>1024)failure=failure.substring(0,1024);ex.printStackTrace(System.out);}
        actions.add(map("table",t.name(),"stage","FULL_COMPACT_ATTEMPT","oneAttempt",true,"preparedMessages",messages,"failure",failure));caps();after(t,"FULL_COMPACT",n,rows());
        n=latest(t);batch(t,"REINSERT",rows(value(2,"revived")),RowKind.INSERT);after(t,"REINSERT",n,rows(value(2,"revived")));filters(t);
    }
    private static void constructedFullMask(Catalog catalog) throws Exception {
        FileStoreTable t=create(catalog,"dv_api_fullmask",true);List<Map<String,Object>> first=rows(value(1,"a"),value(2,"b"));
        long n=latest(t);batch(t,"API_VARIANT_INSERT",first,inserts(2));after(t,"API_VARIANT_INSERT",n,first);
        Snapshot selected=t.snapshot(latest(t));var live=active(t,selected,new ArrayList<>());
        if(live.size()!=1||live.get(0).file().level()==0)throw new IllegalStateException("single nonL0 actual active file required for API variant");
        ManifestEntry f=live.get(0);Map<String,Object> raw=physical(local(t.location().toString()).resolve("bucket-0").resolve(f.file().fileName()));long actual=((Number)raw.get("actualPhysicalRows")).longValue();
        if(actual!=2)throw new IllegalStateException("literal actual physical count2");
        BitmapDeletionVector vector=new BitmapDeletionVector();for(long ordinal=0;ordinal<actual;ordinal++)vector.delete(ordinal);
        DeletionVectorsIndexFile writer=t.store().newIndexFileHandler().dvIndex(f.partition(),f.bucket());
        IndexFileMeta returned=writer.writeSingleFile(Map.of(f.file().fileName(),vector));
        n=latest(t);CommitMessageImpl message=new CommitMessageImpl(f.partition(),f.bucket(),f.totalBuckets(),DataIncrement.indexIncrement(List.of(returned)),CompactIncrement.emptyIncrement()).withCheckFromSnapshot(n);
        try(BatchTableCommit commit=t.newBatchWriteBuilder().newCommit()){commit.commit(List.of(message));}
        actions.add(map("table",t.name(),"stage","API_CONSTRUCTED_FULL_MASK","origin","public DeletionVectorsIndexFile.writeSingleFile returned meta -> DataIncrement.indexIncrement -> actual BatchTableCommit; not natural table writer row event","actualTargetFile",f.file().fileName(),"actualRows",actual,"sourceSnapshotBefore",n,"returnedIndexFileName",returned.fileName(),"returnedIndexFileSize",returned.fileSize(),"returnedRangeCount",returned.rowCount()));
        after(t,"API_CONSTRUCTED_FULL_MASK",n,rows());
        n=latest(t);batch(t,"API_VARIANT_REINSERT",rows(value(2,"revived")),RowKind.INSERT);after(t,"API_VARIANT_REINSERT",n,rows(value(2,"revived")));filters(t);
    }
    private static String ocfCodec(byte[] b) throws Exception {
        if(b.length<4||b[0]!='O'||b[1]!='b'||b[2]!='j'||b[3]!=1)return null;
        class Header {int at=4;long number(){long v=0;for(int sh=0;sh<70;sh+=7){if(at>=b.length)throw new IllegalStateException("OCF header");int n=b[at++]&255;v|=(long)(n&127)<<sh;if((n&128)==0)return(v>>>1)^-(v&1);}throw new IllegalStateException("OCF scalar");}byte[] bytes(){long n=number();if(n<0||n>32768||at+n>b.length)throw new IllegalStateException("OCF field");byte[] v=Arrays.copyOfRange(b,at,at+(int)n);at+=(int)n;return v;}}
        Header h=new Header();String codec="null";int fields=0;long n;
        while((n=h.number())!=0){if(n<0){n=-n;long size=h.number();if(size<0||size>b.length)throw new IllegalStateException("OCF map block");}if(n>64||fields+n>64)throw new IllegalStateException("OCF metadata cap");for(int i=0;i<n;i++){String key=new String(h.bytes(),StandardCharsets.UTF_8);byte[] value=h.bytes();if(key.equals("avro.codec"))codec=new String(value,StandardCharsets.UTF_8);}fields+=n;}return codec;
    }
    private static List<Map<String,Object>> inventory() throws Exception {
        List<Map<String,Object>> result=new ArrayList<>();try(Stream<Path> walk=Files.walk(warehouse)) {
            for(Path p:walk.sorted().toList())if(Files.isRegularFile(p,LinkOption.NOFOLLOW_LINKS)) {
                byte[] b=Files.readAllBytes(p);if(b.length>MIB)throw new IllegalStateException("inventory member bound");
                result.add(map("path","warehouse/"+warehouse.relativize(p).toString(),"bytes",b.length,"sha256",sha(b),"ocfCodec",ocfCodec(b)));
            }
        }return result;
    }
    private static void rowKinds(Catalog catalog) throws Exception {
        FileStoreTable t=create(catalog,"mor_rowkinds4",false);
        List<Map<String,Object>> initial=rows(value(1,"before"),value(2,"delete"));
        long n=latest(t);batch(t,"INSERT0",initial,inserts(2));after(t,"INSERT0",n,initial);
        n=latest(t);batch(t,"UPDATE_AFTER2",rows(value(1,"after")),RowKind.UPDATE_AFTER);after(t,"UPDATE_AFTER2",n,rows(value(1,"after"),value(2,"delete")));
        n=latest(t);batch(t,"UPDATE_BEFORE1",rows(value(1,"after")),RowKind.UPDATE_BEFORE);after(t,"UPDATE_BEFORE1",n,rows(value(2,"delete")));
        n=latest(t);batch(t,"DELETE3",rows(value(2,"delete")),RowKind.DELETE);after(t,"DELETE3",n,rows());
        n=latest(t);batch(t,"REINSERT",rows(value(1,"revived-1"),value(2,"revived-2")),RowKind.INSERT,RowKind.INSERT);after(t,"REINSERT",n,rows(value(1,"revived-1"),value(2,"revived-2")));
        for(String value:List.of("before","after","delete","revived-1","revived-2")) {
            ReadBuilder b=t.newReadBuilder().withFilter(new PredicateBuilder(t.rowType()).equal(1,BinaryString.fromString(value)));
            List<Map<String,Object>> actual=read(b);List<Map<String,Object>> expected=value.equals("revived-1")?rows(value(1,"revived-1")):value.equals("revived-2")?rows(value(2,"revived-2")):rows();
            boolean match=same(actual,expected);filterObservations.add(map("table",t.name(),"afterSnapshotId",latest(t),"publicFilter","value = '"+value+"'","literalExpected",expected,"officialFilteredRows",actual,"passed",match));
            if(!match)throw new AssertionError("RowKinds postmerge filter");
        }
    }
    public static void main(String[] args) throws Exception {
        if(args.length!=2)throw new IllegalArgumentException("new-output own-source");Path requested=Path.of(args[0]).toAbsolutePath().normalize();Path root=requested.getParent().toRealPath();
        if(!root.startsWith(Path.of("/private/tmp").toRealPath())||Files.exists(requested,LinkOption.NOFOLLOW_LINKS))throw new IllegalArgumentException("new exclusive tmp output");
        output=Files.createDirectory(requested);warehouse=Files.createDirectory(output.resolve("warehouse"));scratch=Files.createDirectory(output.resolve("scratch"));
        Path source=Path.of(args[1]).toRealPath(LinkOption.NOFOLLOW_LINKS);if(!source.startsWith(root)||Files.size(source)>128*1024)throw new IllegalArgumentException("own bounded source");String sourceHash=fileSha(source);
        boolean success=false;String failure=null;Map<String,Object> classes=new LinkedHashMap<>();
        for(Class<?> type:List.of(PaimonRowKindsReference.class,FileStoreTableFactory.class,CatalogFactory.class,CatalogContext.class,LocalFileIO.class,TableSchema.class,ParquetFileReader.class,FileStoreTable.class,BitmapDeletionVector.class,DeletionVector.class,DeletionVectorsIndexFile.class,IndexFileMeta.class,IndexManifestEntry.class,DataIncrement.class,CompactIncrement.class,CommitMessageImpl.class,BatchTableCommit.class,PredicateBuilder.class,RowKind.class,BatchTableWrite.class))classes.put(type.getName(),classSha(type));
        try {
            FileIOLoader loader=new FileIOLoader(){public String getScheme(){return "file";}public FileIO load(org.apache.paimon.fs.Path p){URI u=p.toUri();if(!"file".equals(u.getScheme())||!Path.of(u).toAbsolutePath().normalize().startsWith(warehouse))throw new IllegalArgumentException("file warehouse only");return LocalFileIO.create();}};
            CatalogContext context=CatalogContext.create(Options.fromMap(Map.of("warehouse",warehouse.toUri().toString(),"metastore","filesystem")),new Configuration(false),loader,loader);
            try(Catalog catalog=CatalogFactory.createCatalog(context)) {
                catalog.createDatabase("fixture",false);classes.put(catalog.getClass().getName(),classSha(catalog.getClass()));
                rowKinds(catalog);
            }
            caps();success=true;
        } catch(Exception|AssertionError ex) {failure=ex.getClass().getName()+": "+ex.getMessage();throw ex;}
        finally {
            if(!sourceHash.equals(fileSha(source)))throw new IllegalStateException("source changed");
            writeJson(output.resolve("report.json"),map("scope","Official published2.1 reference only; no native/PW/SDK/source-to-JAR/adoption authority","status",success?"passed":"failed","failure",failure,"sourceSha256",sourceHash,"loadedDriverClassSha256",classSha(PaimonRowKindsReference.class),"apiClassSha256",classes,"javaRuntime",System.getProperty("java.runtime.version"),"javaVendor",System.getProperty("java.vendor"),"inputRows",inputRows,"physicalRows",physicalRows,"inputEvents",inputs,"actions",actions,"observations",observations,"filterObservations",filterObservations,"physicalFiles",new ArrayList<>(physical.values()),"members",inventory()));
        }
    }
}
