# HDFS 大目录浏览测量（2026-11-22）

本次研究以 `b01584edbc2122309bd7ca21c48291e36c81e614` 为代码基线，覆盖
#1088 合入后通过 Host Storage Access Layer 浏览 HDFS 的路径。#1098 要求用
10,000、100,000 和 1,000,000 项目录测量首屏、翻页、内存和 NameNode 请求数，
再由所有者决定目录能力。S3 的驻留策略和性能记录来自暂停分支，作为设计参照。
[#1098](https://github.com/prisena/prisena/issues/1098) ·
[存储访问层](../ARCHITECTURE.md#storage-access-layer) ·
[Storage Browser](../STORAGE_BROWSER.md#hdfs-on-the-remote-development-selection)

## 当前实现

- **一次 Slice 观察一个目录。** Driver 先用 `getFileInfo` 检查目录类型和
  HDFS File ID，再调用 `getListing`。NameNode 支持从上一条名称之后继续列举。
  Prisena 的请求携带路径、`startAfter` 和 `needLocation=false`，解析器按
  Java 有符号字节序检查每个名称严格递增。现有 `ListContinuation` 绑定同一
  Storage Access 操作与目录。Driver 结束时交回的续传为空，下一 Slice 从头
  列举。声明为 `RestartOnly`、`ForwardOnly`、`RestartTraversal`，区间重列
  仍是 `NotQualified`。
  [Driver 声明](../../crates/prisena-core/src/workspace_browser/driver/hdfs/mod.rs) ·
  [Driver 操作](../../crates/prisena-core/src/workspace_browser/driver/hdfs/operation.rs) ·
  [Storage Access 请求类型](../../crates/prisena-storage-access/src/contract.rs) ·
  [NameNode 客户端](../../crates/prisena-hdfs-nn/src/client.rs) ·
  [响应解析](../../crates/prisena-hdfs-nn/src/metadata.rs) ·
  [Hadoop ClientProtocol](https://hadoop.apache.org/docs/current/hadoop-project-dist/hadoop-hdfs-client/build/source/hadoop-hdfs-project/hadoop-hdfs-client/target/api/org/apache/hadoop/hdfs/protocol/ClientProtocol.html#getListing(java.lang.String,byte%5B%5D,boolean))
- **检查、投影与请求各有上限。** 同一遍历最多检查 10,000 条已接受的 NameNode
  状态，累计最多投影 5,000 条。通用 Browser 策略另外限制一次原生交付最多
  500 行、每个目录租约最多保留 20,000 行和 32 MiB，调度器还应用共享资源限额。
  每个 Storage Access 列目录操作最多 15 秒、64 个逻辑请求、192 次物理尝试和
  64 MiB 线上字节，文件内容字节额度为零。`getFileInfo` 与各批 `getListing`
  共享同一组操作额度，Kerberos 获取票据也在其中计数。有效期限还受 Slice
  的期限约束。页面条数、驻留计费和进程内存分别测量。
  [HDFS 列目录实现](../../crates/prisena-storage-access/src/hdfs.rs) ·
  [Browser 策略](../../crates/prisena-core/src/workspace_browser/policy.rs) ·
  [操作额度](../../crates/prisena-storage-access/src/budget.rs) ·
  [操作与调度](../ARCHITECTURE.md#operation-envelopes-and-process-limits) ·
  [ADR-0299 第 1、4 条](../decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md#decision)
- **服务端批大小影响实际可达条目数。** NameNode 通过 `dfs.ls.limit` 限制每批
  条目数，`getListing` 请求没有页面长度。访问层先把已接受的整个响应记入检查数，
  然后按本批投影容量截取前缀，续列从最后一个已取用的名称开始。若服务端一批
  比 Driver 本次可交付的条数大，后续 RPC 可能重复收到前一批未取用的后缀。若
  后续响应超过剩余检查额度，解析器会拒绝这批。反之，每个响应很小也可能先耗尽
  请求或时间额度。因此实际可达量要靠测量确定，5,000 是上限。
  [HDFS 列目录实现](../../crates/prisena-storage-access/src/hdfs.rs) ·
  [NameNode 响应解析](../../crates/prisena-hdfs-nn/src/metadata.rs) ·
  [检查与可见上限单测](../../crates/prisena-storage-access/src/hdfs_tests.rs) ·
  [Hadoop NameNode 参数](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-hdfs/hdfs-default.xml)
- **翻页使用驻留窗口。** 已驻留的下一页可在 Host 内切换，列举进行中也可等候
  下一批。已回收的窗口无法从源端定位。条目或请求额度耗尽时，当前 Pass
  结束为 `Partial`，原因分别为 `Entries` 或 `Requests`。当前实现将
  `Entries` 标为 `CoverageLimited`，`Requests` 则暂停。下一次获准的显式
  刷新从首项开始。协议到尾时使用 `ServerReported`，目录并发插入、删除或改名
  时分批结果可能错过或重复观察条目。
  [窗口导航](../../crates/prisena-core/src/workspace_browser/browser.rs) ·
  [覆盖状态](../../crates/prisena-core/src/workspace_browser/reconcile.rs) ·
  [ADR-0245 D-H4](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md#decision) ·
  [Hadoop 的列目录一致性说明](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-common/filesystem/filesystem.html)

## 测量方法与结果

2026-11-22，macOS 27.0.1 (26A434) arm64、Rust 1.98.1、未优化的
Core 测试构建，关闭调试信息和增量编译。NameNode 运行于既有的
Hadoop 3.5.0 arm64 固定镜像，SIMPLE 认证，环回连接。使用同一镜像里的
Offline Image Viewer 从格式化的 FSImage 生成三个目录，目录项为等长 ASCII
名称的空子目录。启动原版 NameNode 后，标准 `hdfs dfs -count` 核对了实际
条目数。每组服务端批大小各启动一个容器，在同一已启动的 NameNode 上交替测试
三种规模，每次新建 Core 进程、Root、连接和视图。
[固定 Hadoop 镜像](../../spikes/hdfs-app-acceptance/README.md#pinned-runtime) ·
[Offline Image Viewer](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-hdfs/HdfsImageViewer.html#ReverseXML_Processor)

- 首屏从创建应用 Browser 和绑定 Root 前计时，到 Core 测试消费者收到完整的第一组
  50 行并提交 `Ack`。无法发布首屏时记录收到的终止状态及其耗时。
- 翻页从发送当前游标的 `Next` 到测试消费者收到新窗口并提交 `Ack`。
  每窗逐行核对名称与顺序，依次翻到前进游标用尽，记录全部翻页耗时及最终覆盖。
- Rust 计数分配器从启动 Browser 到最后一页观察结束，记录 Core 堆峰值，包含基线、
  测量消费者和命令处理，单位为活跃的 Rust 请求分配字节。同步记录 Browser
  调度器的峰值预留和最终驻留行。
- 每次运行前后读取原版 NameNode 的同步审计日志。按目录统计
  `getfileinfo` 和 `listStatus` 的差值。取差窗口从服务就绪后的首次测量开始。

从仓库根目录运行。脚本每次自动清理自建的临时容器，保留 stdout 上的逐样本记录。

```sh
export CARGO_TARGET_DIR="$(mktemp -d /private/tmp/prisena-hdfs-scale.XXXXXX)/target"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
python3 -I -B spikes/hdfs-app-acceptance/directory_scale.py --listing-batch 1000
python3 -I -B spikes/hdfs-app-acceptance/directory_scale.py --listing-batch 256
cargo clean --target-dir "$CARGO_TARGET_DIR"
```

### 结果

每种目录规模和批大小各运行五次，共 30 次。每批 256 条时，每次翻页 99 次，
表中的 p50 和 p95 来自每种规模共 495 次翻页，p95 使用最近秩。
每次均发布和驻留 5,000 行，结束为 `Partial(Entries, restartRequired=true)`。
NameNode 的每次总请求固定为一次 `getFileInfo`、20 次 `getListing`。

| 目录项 | 首屏中位数（范围），ms | 首次翻页中位数，ms | 翻页 p50 / p95，ms | Core Rust 堆峰值范围，B | Browser 预留峰值范围，B |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 10,000 | 18.90 (17.07–27.98) | 2.49 | 14.26 / 46.42 | 3,494,234–3,505,089 | 45,098,002–45,115,802 |
| 100,000 | 18.07 (15.64–20.43) | 2.44 | 14.29 / 47.29 | 3,502,954–3,507,671 | 45,098,279–45,113,975 |
| 1,000,000 | 18.24 (14.89–18.70) | 2.42 | 14.33 / 49.27 | 3,501,863–3,506,871 | 45,100,648–45,114,252 |

镜像的 `hdfs getconf -confKey dfs.ls.limit` 报告默认值为 1,000。默认批大小
下每次请求只有一次 `getFileInfo`、一次 `getListing`，终止为
`Partial(Authorization, restartRequired=true)` 与 `Paused(Protocol)`。
三种规模均发布和驻留 0 行，首屏与翻页样本数均为 0。

| 目录项 | 收到暂停的中位数（范围），ms | Core Rust 堆峰值范围，B | Browser 预留峰值，B |
| ---: | ---: | ---: | ---: |
| 10,000 | 38.12 (35.24–79.33) | 358,064–358,192 | 36,970,742 |
| 100,000 | 38.92 (35.05–39.57) | 358,033–358,209 | 36,971,743 |
| 1,000,000 | 36.87 (35.83–38.58) | 358,049–358,161 | 36,972,744 |

默认批大小下，Storage Access 读出原版 NameNode 的首批并剪裁为 500 行。
Driver 把这些行映射为原生条目时，临时诊断在拒绝点看到投影向量
`len=500`、`capacity=512`，超过 Browser 的 500 槽原生批容量上限，
触发 `Protocol` 暂停。每批 256 条给出对照，正常进入驻留窗口。该问题发生在
客户端批次构造与核心边界，独立于目录总条目数和跨 Slice 续传选择。
[Driver 投影](../../crates/prisena-core/src/workspace_browser/driver/hdfs/operation.rs) ·
[原生批容量检查](../../crates/prisena-core/src/workspace_browser/browser.rs)

### 默认批容量修复后的复测

#1188 将原生批的向量容量设为该批实际交付的条目数。复测使用同一镜像、
三个目录、默认 1,000 条批大小及相同计时口径，每种规模运行五次。全部运行均
翻到第 5,000 条并保留 5,000 行，结束为 `Partial(Entries, restartRequired=true)`。
每次为一次 `getFileInfo`、十次 `getListing`，每种规模计入 495 次翻页。
[修复与 500 行回归测试](https://github.com/prisena/prisena/commit/73222e82d27592aa43d1510c53178d5b2d45a12a)

| 目录项 | 首屏中位数（范围），ms | 首次翻页中位数，ms | 翻页 p50 / p95，ms | Core Rust 堆峰值范围，B | Browser 预留峰值范围，B |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 10,000 | 44.25 (43.05–59.88) | 2.72 | 14.22 / 63.80 | 3,533,836–3,545,183 | 45,157,234–45,172,934 |
| 100,000 | 44.22 (43.16–46.85) | 2.73 | 13.99 / 66.53 | 3,536,616–3,540,477 | 45,158,235–45,173,935 |
| 1,000,000 | 43.78 (42.35–46.40) | 2.79 | 13.91 / 64.00 | 3,530,548–3,537,449 | 45,159,236–45,174,936 |

三个规模的请求数与可达前缀一致，实验表明当前递增的目录规模由既有
扫描与投影边界吸收。实测覆盖的是含有空子目录的只读回环夹具。

## 可选路径与条款变动

### A. 保持当前边界

每次显式浏览以当前前缀为限。用户可在驻留范围内翻页，超限原因继续披露。
ADR-0235 第 6 条和数值限制、ADR-0245 D-H4、ADR-0243 第 1、2、3(a)
条及 ADR-0298 第 7 条均可沿用。本次测量可更新 ADR-0243 所引用的可达范围证据，
在 100,000 项目录的验收记录里注明该边界是否阻断实际工作流。
[ADR-0235](../decisions/0235-freeze-storage-browser-observation-contract.md#decision) ·
[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md#decision) ·
[ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md#decision) ·
[ADR-0298](../decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md#decision)

### B. 按需跨 Slice 续列，采用与 S3 相同的驻留窗口

把 5,000 条终止整个目录观察的规则改为每 Slice 的可交付额度，由同一 Pass 下的
后续 Slice 在用户继续向前时续列。目录租约采用 D8 的 20,000 行及 32 MiB
驻留上限，回看依赖尚未回收的窗口。每个 Slice 仍可按 10,000 条检查额度和现有
请求、时间和字节限制结束。每个继续列举的 Slice 各自产生目录身份检查和后续
NameNode 列目录请求。历史 S3 测试确认过在 20,000 行驻留约束下前向推进，
HDFS 的可达范围与开销需要在其自己的请求和响应配置下验证。
[历史 S3 性能实测](storage-browser-performance-20261031.md#82-wp13-需要的四个数据点) ·
[Browser 策略](../../crates/prisena-core/src/workspace_browser/policy.rs)

- **ADR-0235 第 6 条和数值限制。** 第 6 条和数值段明确准许同一目录
  的跨 Slice 续列，更新 `RestartOnly` 声明及 5,000 条的适用范围。依第 2、3、4
  条定义 Driver 专有的原生续传和准入。只在已提交至观察的批次边界保存最后一个
  名称，续传绑定目录、原连接修订、Binding、所有者、Pass 及相应纪元。下一
  Slice 重新验证授权与 File ID，再在新的有限操作额度内发起请求。取消、撤销、重绑
  定和跨所有者复用均应拒绝续传。现有 `Next` 可表达前向动作，区间重列继续为
  `NotQualified`。
  [ADR-0235](../decisions/0235-freeze-storage-browser-observation-contract.md#decision) ·
  [ADR-0238 CR-1 第 2、3、4、10 条](../decisions/0238-revise-storage-browser-contract-v2.md#coordinators-contract-rulings)
- **ADR-0245 D-H4 第一项及 ADR-0298 第 7 条。** D-H4 改为一个目录可在多个
  有限 Slice 观察，定义每 Slice 额度、可恢复的边界和真正的覆盖限制。修改
  ADR-0298 第 7 条中对应的延期约定。D-H4 第二项的 `ServerReported` 仍适用，
  页间观察继续按原生只读协议记录。若证据支持调整单次操作的时间、
  请求或字节额度，另行修订 ADR-0299 第 1 条的列目录行。
  [ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md#decision) ·
  [ADR-0298](../decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md#decision) ·
  [ADR-0299](../decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md#decision)
- **ADR-0243 的现状范围及第 3(a) 条。** 由所有者批准的 HDFS 续传修订满足
  第 3(a) 条的 HDFS 前置条件，随之更新 HDFS 可达范围。第 2 条要求为按需
  翻页记录 T1 和 T4 的依据，其中包含大目录是否阻断工作流、目标源的原生验收及
  D8 数值复核。第 1、4 条继续约束为驻留窗口并排除 HDFS 索引。若需求是源端
  跳回已回收窗口，还需在 ADR-0235 第 6、7 条、D-H4 的区间重列约定以及
  ADR-0243 第 3(a) 条中另行定义重定位和需要的证据。
  [ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md#decision) ·
  [ADR-0235](../decisions/0235-freeze-storage-browser-observation-contract.md#decision) ·
  [ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md#decision)

### C. 只扩大单 Slice 能看到的目录前缀

在证据支持的范围内提高一次遍历的检查及可见条目额度，例如向 D8 驻留上限靠近。
前向覆盖仍在本次 Slice 的第一个触发限额处停止。该方案适用于只需更多首段条目
的工作流。服务端批大小、重复读取、保留字节及请求或时间额度都会影响可达量。
需要修改 ADR-0235 数值段及 ADR-0245 D-H4 第一项的两个条目上限，更新 ADR-0298
第 7 条对旧上限的引用，以及 ADR-0243 的 HDFS 可达范围。ADR-0235 第 6 条的
重启声明、ADR-0243 第 3(a) 条的续传前置条件继续适用。若单次操作额度也须
变化，修订 ADR-0299 第 1 条的列目录行。若提高 D8 驻留额度，一并复核
ADR-0235 数值段的结构上限。
[ADR-0235 数值限制](../decisions/0235-freeze-storage-browser-observation-contract.md#decision-gates-and-numerical-limits) ·
[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md#decision) ·
[ADR-0298](../decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md#decision) ·
[ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md#decision) ·
[ADR-0299](../decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md#decision)

三个方案均以普通 Hadoop 集群提供的原生只读 `getListing` 和 `getFileInfo`
为基础，沿用 ADR-0297 第 1、6、13、14 条和 ADR-0298 第 2、3 条的集群保护、
会话及授权边界。涉及契约变更的条款由新记录修订，ADR-0235 第 1 条规定的
CR 流程适用于观察或 wire 契约的变更。
[ADR-0297](../decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md#decision) ·
[ADR-0298](../decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md#decision) ·
[ADR-0235](../decisions/0235-freeze-storage-browser-observation-contract.md#decision)

## 推荐与所有者决定

默认配置复测覆盖全部现有 5,000 行前缀。建议采用方案 A，沿用 10,000 条检查
和 5,000 条可见边界。若有必须翻过可见边界的实际流程，可采用方案 B 继续向前，
并把每 Slice 请求与每租约驻留开销保留为独立限制。方案 C 适用于明确需要更长
首段的流程。跨 Slice 声明及数值待所有者在 #1098 决定。
[#1098](https://github.com/prisena/prisena/issues/1098)
