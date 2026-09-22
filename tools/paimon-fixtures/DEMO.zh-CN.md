# Paimon 标准演示样例

这是 Prisena 本地只读检查的真实 Paimon 样例集。十张小表覆盖当前主要展示路径，全部来自仓库已审核的 Java Paimon 1.3.1 / Spark 3.5.3 数据。不同表配置分别展示不同功能；不是一张包含全部特性的人工拼接表。

## 打开方式

在 Prisena 中通过本地文件夹选择器打开本目录作为 Workspace Root，然后在 Explorer 中打开下表对应的表目录。也可以通过 Open 菜单的 Paimon 入口直接选择某个表目录。

建议先看 `partitioned_buckets`，沿着“表 → 当前修订 → 分区 → 桶 → 数据文件 → Row Group → Column Chunk → Page”走一遍，再看主键合并和删除向量。

| 表目录 | 主要看点 | Query 预期行数 |
| --- | --- | --- |
| `append_only` | 最简基线；Snapshot、Schema、Manifest、Parquet 文件与 Preview | 5 |
| `pk_mor` | 主键更新、删除、合并；Manifest ADD/DELETE、活跃与非活跃文件 | 3 |
| `partitioned_buckets` | east/west 分区、固定桶 0/1、七个活跃 Parquet 文件身份 | 12 |
| `pk_changelog` | 普通与 Changelog Manifest List、Changelog artifacts | 2 |
| `dynamic_pk` | 动态桶 0–3、四个 HASH 索引条目 | 8 |
| `showcase_pk_dv` | Snapshot 5 的非空删除向量；文件关联、offset=1、length=22、cardinality=1 | 3 |
| `pk_dv` | Snapshot 8 的空 DV 声明，对比非空状态 | 3 |
| `schema_evo` | 绑定 Schema 1；新增 age，旧文件仍是 Schema 0 | 3 |
| `orc_append` | ORC Stripe、Column、Stream；Preview、Introspect、Physical entries、Stored payload | 3 |
| `avro_append` | Avro Header、Writer Schema、Data Blocks；Preview、Block Introspect、Stored payload | 4 |

## 一次完整演示

现在可以直接点击表、Snapshot、Current Revision、分区或桶页面右上角的 **Preview data**，在底部 Preview 查看该范围的逻辑行；不需要编写 SQL，也不会创建 Run Tab。`partitioned_buckets` 表级应有 12 行，east 分区有 6 行，每个桶有 3 行。进入数据文件后，Preview 继续显示物理记录。逻辑 Preview 当前支持本地表。

1. 打开 `partitioned_buckets`，查看 Overview、Bound Revision 下的元数据血缘和 Current state；结合 Outline 与 Breadcrumb 导航。
2. 进入 Physical layout，逐级选择 Partition Identity、Bucket Coordinate，再 Reveal data file。进入 Parquet 文件的 Row Group、Column Chunk、Page。
3. 查看 Preview。点击 Page 的 Introspect，观察内联结构证据及 Physical entries；进入 Stored payload 查看保留的字节样本。仅选择 Page 不会自动执行 Introspect。
4. 打开 Query，把 `queries/partitioned_buckets.sql` 的内容复制到 SQL 编辑器并运行。成功后在独立 Run Tab 查看 Summary、Plans、Results、Arrow。
5. 打开 `pk_mor`，运行对应 SQL，应得到 `(1,a1)、(2,b2)、(4,d1)`。比较逻辑查询结果和底层文件记录；物理记录数不等于逻辑行数。
6. 打开 `showcase_pk_dv`，从 Table indexes 进入 Deletion Vector，查看声明及关联文件。查询结果应为 `(1,a1)、(2,b2)、(3,c1)`。对比 `pk_dv` 的空 DV 状态。
7. 依次查看 Changelog、HASH 索引、Schema 演进、ORC 与 Avro 表。`schema_evo` 查询中旧行的 age 为 NULL，新行是 `(3,c,30)`。

每个 `queries/*.sql` 都对应同名表，查询使用当前 Session 的固定表名 `data`。SQL 文件是复制执行的辅助材料，不是自动导入脚本。

## 范围与来源

本次导出验证（2026-09-07）：全部复制文件的字节比对、校验清单和拒绝覆盖检查通过。重新编译的 `observe_fixture_matrix` 对 append_only、pk_mor、schema_evo、orc_append、partitioned_buckets、pk_changelog、avro_append 的结构与查询校验通过；pk_dv 和 dynamic_pk 报 `Manifest occurrence lost its retained artifact relation`。showcase_pk_dv 不在该验证器的表清单中，其预期值来自已有审核记录。后续 Paimon Logical Preview 实现中，十张样例的 Preview 都已通过与生产 SQL 结果的对照；原生界面验证了表级 12 行、east 分区 6 行和桶级 3 行。上述旧 Manifest 验证器错误仍是单独的元数据投影问题，不表示这些表不能执行 SQL 或逻辑 Preview；全路径验收仍不能由此推断。

这些是小规模功能演示数据，不用于性能压测。索引存在不表示查询使用了索引。History/Revision Change、同次 Query Scan Account 和表级索引载荷 Physical Artifact Detail 尚未实现，不能靠样例补齐。当前产品仍是开发中的本地检查应用；Paimon 需要显式开发配置，默认仅启用 Parquet。

`showcase_pk_dv` 从已审核的 `pk_dv` 复制，仅移除晚于 Snapshot 5 的 Snapshot JSON 并修改 LATEST；所有 Manifest、索引与数据载荷保持原始字节。其他表完整复制。来源记录见 `PROVENANCE.md`（其中仓库相对路径指向原项目）。

本目录可整体复制到其他机器。`checksums.json` 记录除自身外全部文件的相对路径、大小和 SHA-256，用于检查搬运完整性，不是签名或独立语义验证。

在源仓库中生成和校验：

```bash
python3 tools/paimon-fixtures/export-demo.py
python3 tools/paimon-fixtures/export-demo.py --verify
```

导出默认位于 `test-data/paimon-demo`，可用 `--output /新的目录` 指定其他位置。生成器拒绝覆盖已有目录；重新导出请指定新目录。生成过程不需要网络、Docker 或 JVM，也不改写已有样例。
