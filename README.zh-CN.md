# Prisena

[English](README.md) · **简体中文**

**看清 Parquet 文件里到底有什么。**

Prisena 是一款 macOS 桌面数据工程工作台。你可以逐层查看一个文件，从 schema、Row Group（行组）一直到单个 Page（页）的字节；然后直接对它执行 SQL，看到 Apache DataFusion 实际执行的计划。

**网站：[prisena.app](https://prisena.app/zh/)** · [下载](https://github.com/prisena/prisena/releases) · [用户手册](docs/USER_GUIDE.md)（英文）

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/overview-dark.webp">
  <img src="docs/assets/readme/overview-light.webp" alt="prisena-demo.parquet 的 Overview 页面：行数、Row Group 数和列数，按比例绘制的文件字节布局，以及按存储字节数着色的 Row Group 与列的矩阵。" width="100%">
</picture>

<sub>截图来自界面预览（`bun run dev:browser`），它回放的是 Worker 为示例文件录制的响应。界面目前只有英文。</sub>

> [!NOTE]
> **状态：早期开发阶段。** 每个发布版本都附带一个适用于 Apple 芯片 Mac 的未签名构建，你也可以从源码构建。Parquet 是默认产品；下文列出的其他格式和远程存储属于开发构建，需要从源码构建。Prisena 是独立项目，不是 Apache 软件基金会的官方项目。

## 为什么做 Prisena

Prisena 帮数据工程师回答关于一个文件的三个问题，不用在各种命令行工具之间来回切换：

1. 这个文件声明了怎样的结构和元数据？
2. 对这条 SQL，查询引擎计划了什么，又实际执行了什么？
3. 这次执行产出了哪些行和 Arrow 批次？

界面上的内容都来自文件本身或引擎自己的输出。如果 Prisena 只读取或只保留了其中一部分，页面会标明具体是多少。

## 能做什么

- **按比例看布局。** Structure overview（结构总览）按 footer 的声明，把文件的各个字节区域按比例画出来，并展示行数和字节在各个 Row Group、各列之间的分布。
- **逐层查看结构。** 从 footer 和嵌套 schema，到 Row Group、Column Chunk（列块）和物理 Page。每一层都能看到压缩方式、编码和统计信息，以及文件中存在的索引和 Bloom filter 元数据。还可以预览当前页面对应的一段数据行。
- **把一个 Page 读到字节。** 打开任意 Page，查看它的头部、解码后的条目和完整字节，支持十六进制和二进制视图，各部分用不同颜色标出。选中若干字节，就能看到它们按数值解读的结果，以及它们属于头部的哪个字段。
- **执行 SQL，并留下它做过的事。** Apache DataFusion 以只读方式执行 SQL：当前文件对应表 `data`，另有 `row_groups`、`column_chunks`、`pages` 等元数据表可以查询。每次运行都有自己的标签页，里面有结果、以图形或引擎原文呈现的执行计划，以及按算子汇总的运行指标。
- **生成测试数据。** 生成源自 TPC-H 的 Parquet 数据集，Row Group、Page、压缩、字典编码和索引都可以配置。生成时绝不覆盖已有的输出目录。
- **多项排查并排进行。** 同时打开多个文件，把标签页排进分栏或独立窗口，并在访问过的位置之间前进后退。每个文件的修订版本和查询运行互不影响。
- **始终只读。** Prisena 不会写入它打开的数据，不发送遥测，也没有自动更新通道。

[用户手册](docs/USER_GUIDE.md)（英文）介绍了每个页面、页面旁边的各个 Tool、操作手势和快捷键。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/page-bytes-dark.webp">
  <img src="docs/assets/readme/page-bytes-light.webp" alt="一个字典 Page 的 Bytes 页面：头部和压缩后的负载以十六进制网格加 ASCII 的形式显示，Selected bytes 工具把第一个字节解读为 Page 头部的 type 字段。" width="100%">
</picture>

<sub>一个字典 Page 的字节。Selected bytes 工具把第一个字节解读为 Page 头部的 `type` 字段。</sub>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/query-run-dark.webp">
  <img src="docs/assets/readme/query-run-light.webp" alt="一次查询运行：以算子图形式展示、带有指标的已执行物理计划，选中算子的属性，以及结果行。" width="100%">
</picture>

<sub>一次查询运行：以图形展示的已执行物理计划、选中的算子，以及结果行。</sub>

## 格式与存储

Parquet 是默认产品，也是默认构建里唯一的格式。`bun run dev` 还会编译另外八个开发中的插件。它们都只支持本地、只读访问，并且各自只支持特定的一组形态（profile）；具体支持范围，以及哪些内容已在原生应用中验证过，记录在各插件的指南里。

| 格式 | 打开对象 | 能看到什么 | 构建 |
| --- | --- | --- | --- |
| [Parquet](plugins/formats/parquet/README.md) | `.parquet` 或 `.pq` 文件 | 结构、Preview、Page 详情与字节、SQL、测试数据生成 | 默认 |
| [ORC](plugins/formats/orc/README.md) | `.orc` 文件 | Schema、Stripe、列与 Stream、Row Index 与 Bloom 详情、Stream 字节、Preview、SQL | 开发 |
| [Avro](plugins/formats/avro/README.md) | `.avro` 对象容器文件（OCF） | 文件头、writer schema 与数据 Block、Block 字节、Preview、SQL | 开发 |
| [CSV](plugins/formats/csv/README.md) | `.csv` 或 `.tsv` 文件 | 概览、推断出的 schema、样例行、SQL | 开发 |
| [DuckDB](plugins/formats/duckdb/README.md) | `.duckdb` 或 `.ddb` 文件 | Catalog、表 Preview、多表 SQL | 开发 |
| [Delta Lake](plugins/paused/delta/README.md) | 表目录 | 日志与 checkpoint 元数据、Preview、SQL、数据文件 footer | 暂停，待 `deltalake-core` 支持 DataFusion 56 |
| [Iceberg](plugins/formats/iceberg/README.md) | 表目录 | 当前快照的元数据、Preview、SQL、数据文件 footer | 开发 |
| [Hudi](plugins/formats/hudi/README.md) | 表目录 | 版本 6 的 Copy-on-Write 与 Merge-on-Read 表：Preview、SQL、base 文件 footer | 开发 |
| [Paimon](plugins/formats/paimon/README.md) | 表目录 | 快照、schema 与 manifest 元数据、Preview、SQL | 开发 |

[格式目录](docs/FORMAT_CATALOG.md)列出了每个已声明的 Function 和构建选择。

另有一个单独的开发构建选择，为远程存储提供 Connections（连接）。它只读取单个 Parquet 文件：

| 存储 | 浏览 | 打开 Parquet 文件 |
| --- | --- | --- |
| HDFS（SIMPLE 或 Kerberos） | 已挂载的目录 | 范围读取：Preview、Page 读取、SQL |
| S3 及兼容存储 | 已挂载的 bucket 前缀 | 范围读取：Preview、Page 读取、SQL |
| SFTP | 已挂载的目录 | **Open Copy**：最大 512 MiB 的临时副本 |
| FTPS | 已挂载的目录 | **Open Copy**：最大 512 MiB 的临时副本 |

启动方式是 `PRISENA_BUILD_CONFIG=build-configs/loopback-development.json bun run dev`。凭据保存在本地的[凭据库](docs/CREDENTIAL_VAULT.md)中，可以用主密码保护。详见 [HDFS Connections](docs/HDFS_CONNECTIONS.md)、[HDFS 读取范围](docs/HDFS_REMOTE_READING.md#reading-scope)、[S3 浏览](docs/STORAGE_BROWSER.md#s3-on-the-remote-development-selection)、[SFTP Open Copy](docs/SFTP_CONNECTIONS.md#opening-files) 和 [FTPS Open Copy](docs/FTPS_CONNECTIONS.md#opening-files)。

## 快速开始

### 安装发布版本

从 [Releases](https://github.com/prisena/prisena/releases) 下载适用于 Apple 芯片的 `.dmg`，打开后把 Prisena 拖进“应用程序”文件夹。它需要 macOS 26 或更新版本，包含默认产品（仅 Parquet）。

这个构建没有使用 Developer ID 签名，也没有经过公证，所以 macOS 会拦截首次启动。先打开一次，然后在“系统设置 → 隐私与安全性”中点按“仍要打开”。在此之前，建议先用同一版本里的 `SHA256SUMS.txt` 核对下载的文件。

### 从访达打开文件

用默认配置执行 `bun run app:build` 构建 Prisena 后，在访达中右键点按 `.parquet` 或 `.pq` 文件，选择 **打开方式 → Prisena**。要让这类文件双击时都用 Prisena 打开，选中一个文件，按 **⌘I**，在**打开方式**中选择 **Prisena**，再点按**全部更改**。如果访达将两个扩展名视为不同类型，请分别设置。

### 环境要求

从源码构建需要：

- macOS 26 或更新版本，并通过 `xcode-select` 选中 Xcode 26.4 或更新版本；
- 通过 `rustup` 安装的 Rust 和 Cargo；经过测试的工具链 1.98.1 固定在 `rust-toolchain.toml` 中，首次启动时自动准备；
- Protobuf 编译器 `protoc`；参考版本为 33.4，36.2 也已验证；
- 首次构建需要联网，或者本地已有完整的依赖缓存。

Bun 固定为 1.4.2。如果本机没有 Bun 或者版本不一致，启动脚本会下载一份只在项目内使用的副本。

### 运行应用

在仓库根目录执行：

```bash
bun run dev
```

`npm run dev` 和 `./run-dev.sh` 启动的是同一个启动脚本，不需要另外执行安装步骤。首次启动要下载并编译整个依赖图，需要等一段时间；`target/` 下的构建缓存可能占用数 GB。如果只想编译 Parquet 插件，执行 `PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run dev`。

1. 选择 **Open File…**，打开一个 Parquet 文件。仓库自带的 [`test-data/prisena-demo.parquet`](test-data/prisena-demo.parquet) 可以直接使用。
2. 沿着 Outline 或各页面上的链接，从 Overview 进入 Schema、Row Groups、Column Chunks 和 Pages。**Preview** 工具显示当前页面对应的数据行。
3. 打开 **Query**，对 `data` 执行 SQL：

   ```sql
   SELECT COUNT(*) AS row_count FROM data;
   ```

4. 在 Run 的页面上查看 Results 和 Plan；如果运行时打开了 Collect metrics，还可以查看 Profile。
5. 要生成样例文件，选择 **Data generator**，选好 TPC-H 表和 Parquet 设置，再指定一个本地输出文件夹。

### 其他命令

| 命令 | 作用 |
| --- | --- |
| `bun run dev:browser` | 用带有模拟标记的数据预览界面；不读取任何文件，也不执行查询 |
| `bun run app:build` | 按默认选择（仅 Parquet）构建未签名的 `Prisena.app` |

[构建 Prisena](docs/BUILD.md)（英文）说明了构建选择、Worker 二进制和其余所有命令。

## 当前限制

- **未签名的预览构建。** 发布版本是面向 Apple 芯片 Mac 的早期开发构建：没有 Developer ID 签名，没有经过公证，没有安装器和自动更新，也不承诺版本之间的兼容性。
- **默认只有一种格式。** 默认产品只包含 Parquet。其余八种是开发中的插件，支持的形态有限。
- **默认只读本地。** 默认构建只读取本地文件和目录。远程存储属于开发构建选择，只支持单个 Parquet 文件；远程存储上的表格式尚未实现。
- **一次查询一个数据源。** SQL 只读，并且限定在一个已打开的文件或表上。不支持把散落着 Parquet 文件的目录当作一张表来查询，也不支持 Catalog 和跨数据源查询。
- **结果是一个窗口，不是导出。** 一次运行默认保留 500 行结果和 64 个 Arrow 批次摘要（可在设置中调整），总数则来自完整的执行。
- **不恢复会话。** 打开的标签页和运行历史只保存在内存里，退出后不会恢复。布局、主窗口的位置和大小以及视图选项会被记住。
- **面向单个受信任的本地用户。** 查询默认没有时间上限，应用也没有整体的内存上限。不要在存有敏感数据的机器上打开不受信任的文件。

[Product Map](docs/PRODUCT_MAP.md#deferred-work-and-limits) 列出了暂缓的工作，[Security](SECURITY.md) 说明了信任模型和已知风险，[Local Acceptance](docs/LOCAL_ACCEPTANCE.md) 记录了哪些内容已在原生应用中验证。

## 文档

以下文档目前只有英文版。

使用 Prisena：

- [用户手册](docs/USER_GUIDE.md)：页面、Tool、手势和快捷键。
- [Product Map](docs/PRODUCT_MAP.md)：当前能力和暂缓的工作。
- [Data Generator](docs/DATA_GENERATOR.md)：数据生成器写出的内容。
- [Storage Browser](docs/STORAGE_BROWSER.md)：浏览本地和远程目录。

构建与贡献：

- [构建 Prisena](docs/BUILD.md)：命令、构建选择和构建标识。
- [贡献指南](CONTRIBUTING.md)：环境搭建、检查项和评审流程。
- [插件开发](docs/PLUGIN_AUTHORING.md)与[格式插件](docs/PLUGINS.md)：如何添加一种格式，以及它要实现的契约。

设计：

- [架构](docs/ARCHITECTURE.md)：模块边界和运行时契约。
- [领域术语表](CONTEXT.md)：Workspace、Session、Run 以及与证据相关的术语。
- [架构决策](DESIGN_DECISION.md)：当前契约的入口和保留的决策记录。
- [第三方声明](THIRD_PARTY_NOTICES.md)：依赖的署名信息。

## 参与贡献

[贡献指南](CONTRIBUTING.md)说明了开发环境、每类改动需要运行的检查和评审流程。新增一种格式只需要一份声明和一个 Rust crate；`bun run plugin:new <id>` 会生成一个可以直接编译的脚手架。

## 许可证

Prisena 以 [Apache License 2.0](LICENSE) 授权。Copyright 2026 Prisena contributors。第三方内容保留各自的许可证，详见[第三方声明](THIRD_PARTY_NOTICES.md)。

Apache Parquet、Apache Arrow、Apache DataFusion、Apache ORC、Apache Avro、Apache Iceberg、Apache Hudi 和 Apache Paimon 是 Apache 软件基金会（The Apache Software Foundation）的商标。Delta Lake、DuckDB、TPC-H 及其他名称是其各自所有者的商标。Prisena 与上述各方均无隶属关系，也未获得其背书。
