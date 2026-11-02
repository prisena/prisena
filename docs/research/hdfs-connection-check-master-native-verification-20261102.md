# HDFS Connection Check：Master password 限定范围原生验证（2026-11-02）

**状态：本轮实际执行的 Master password 子集及清理已完成。** 用户原生启用 Master、导入新 keytab，成功 Check；锁定后取消解锁仍保持 Locked；长时间人工等待后解锁成功，退出重启再次要求密码且成功 Check。记录了 integrity / no-enctype20 / KDC 停止的拒绝与恢复，以及 12 次获取、第 13 次限速、到期仅重新启用按钮和显式恢复。no-enctype20 的实际 Protection 分类有非秘密应答元数据解释：旧 probe 把缺失提示误显示为 `[]`，本轮没有为此改变生产 Rust。这里不把这些有限场景写成完整 vault、C1/WP-H2 或产品验收，也不改写先前 Default key 证据。

范围依据为 [ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)、
[HD-3 执行计划](storage-browser-execution-plan-20261029.md)和
[HD-8 清单](../../spikes/hdfs-app-acceptance/LOCAL_ACCEPTANCE_HDFS_DRAFT.md)中当前已接通的 Connection Check 子集。
先前 [Default key 记录](hdfs-connection-check-native-verification-20261102.md)保留其原始来源与限制。

## 来源与制品

来源目录：`/private/tmp/prisena-native-master-20261102/`。记录来源包括
`artifacts.json`、`observations.json`、`ui-observations.json`、
`import-observation.json`、`check-observation.json`、
`lock-cancel-observation.json`、`unlock-pending-observation.json`、
`unlock-complete-observation.json`，以及 integrity / enctype / kdc 的 switch、
restore、observation、recovery-observation JSON 和 `restart-pending-observation.json`。
后续来源还包括 `restart-complete-observation.json`、`rate-first12-observation.json`、
`rate-13th-observation.json`、`rate-recovery-observation.json`、
`offer-normal-metadata.json`、`offer-no20-metadata.json`、`offer-restore.json`、
`fixture-down.json` 和 `defaults-restored.json`。
环境来自本轮新读取的 `environment.json`、`worker-description.json`、
`fixture-image.txt`。未读取或收录 vault、keytab、密码、票据及其内容。

- 源码：`2d5e68a9078622b85b8977859b920992c7bcb083`，artifact 记录 `clean: true`。
- identifier：`app.prisena.sb-resume-hd3-20261102`；运行模式：`opt-in`。
- Host SHA-256：`357a0e752ae8a7f301fee8f92d445c05229bba230979fc002c6ad20ca5db9997`。
- Worker SHA-256：`bd0033586ca0d20fe0ecbf4af7c104ce81915144ffaf228e0681341c02ea3c22`。
- 本轮环境：macOS **27.0.1（26A434）/ arm64**；`PRISENA_STORAGE_BROWSER=1`；构建选择 `build-configs/default.json`。
- 实际 Worker description：build **01458e2555e4e116**，协议 `prisena-worker-protocol-v3`，仅 `parquet` 插件。
- 本轮重新读取的 fixture image：`sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`。

## 已观察的原生结果

| 步骤 | 实际观察 | 当前结论 |
| --- | --- | --- |
| 启用 Master password | 用户在 native sheet 完成；界面为 `Master password · protected · Unlocked`；未显示 cleanup-required | 该保护状态已观察；不据此声称完整 vault 安全矩阵通过 |
| 导入本轮新 keytab | 用户原生确认；`Settings were committed.`；保护状态仍为 Master password / protected / Unlocked | 正向导入已观察 |
| Master 模式 Check | `NameNode authentication and protection verified`；完整事实见下表 | 本次 NN 认证与保护 Check 通过 |
| 手动锁定后取消解锁 | 显示 `Unlock credentials` sheet，执行 Cancel；结果 `HDFS Check canceled`，保护状态仍为 `Master password · protected · Locked`，Check 控件仍可用 | 取消未解锁，未继续网络获取 |
| 再次 Check，人工等待后解锁 | 13:13:19 verified；保护状态 Unlocked；13:14:19 到期；同一 Connection Revision；UI elapsed 为 3214.85 s，含人工解锁等待 | 长时间人工等待后本次 Check 成功，不能将该总耗时当作网络握手耗时 |
| 随后退出重启、用户再次解锁 | Cmd-Q 后工具确认退出；同一 `.app` 重启为 Master password / protected / Locked，Connection 为 unchecked；显式 Check 再次弹 native sheet；用户解锁后 13:19:00 verified，到期 13:20:00 | 重启后密码要求及成功复读已观察；仍为同一 Revision，UI elapsed 19.47 s 含解锁等待 |

成功 Check 的 UI 事实（2026-11-02，Asia/Shanghai）：

| 字段 | 实际值 |
| --- | --- |
| Observed at | 12:14:29 |
| Ticket expiry | 12:15:29 |
| Elapsed | 16 ms |
| Connection Revision | `revision.6e515898c4a27bd24af25398e03eb4ce` |
| Answered KDC ordinal | 1 |
| Realm / client | `PRISENA.TEST` / `alice@PRISENA.TEST` |
| NameNode SPN | `nn/fixture.test@PRISENA.TEST` |
| Enctype / key bytes | 20 / 32 B |
| Acceptor subkey | false（合法实际值，未改写为 true） |
| auth-conf / AP-REP verified | true / true |

第一段解锁等待记录引用了相邻 clock 读数 `04:19:38 UTC` 与 `04:20:10 UTC`，
两者均为对应 UI 操作前的读数，不是精确 sheet 持续时间测量。40740 ms 的中途
观察窗口没有外部请求。后续 `master-unlock-complete` 实际记录了 13:13:19 成功，
UI 总耗时 **3214.85 s** 包含用户解锁等待；仍为同一
`revision.6e515898c4a27bd24af25398e03eb4ce`，KDC 序号 1、20/32 B、
acceptor subkey false、auth-conf/AP-REP verified true。人工等待后成功是实际结果，
但本记录没有独立测量该次网络阶段的耗时。

## 外部协议观察

| 原始 JSON | 窗口 ms | 外部 KDC | NameNode |
| --- | ---: | --- | --- |
| `import-observation.json` | 784277 | 无 | 无外部连接/RPC |
| `check-observation.json` | 94552 | AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 外部连接 1、alice 认证 1、auth-conf 1 |
| `lock-cancel-observation.json` | 208495 | 无 | 无外部连接/RPC |
| `unlock-pending-observation.json` | 40740 | 无 | 无外部连接/RPC |
| `unlock-complete-observation.json` | 3261927 | 外部 AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 外部连接 1、alice 认证 1；auth-conf 总数 2 含内部活动，不能全部归给应用 |
| `integrity-observation.json` | 36342 | 外部 AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 外部连接 1；authenticatedClients 没有 alice；auth-conf 总数 2 不分来源，见下节 |
| `integrity-recovery-observation.json` | 20492 | AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 外部连接 1、alice 认证 1、auth-conf 1 |
| `enctype-observation.json` | 29695 | 仅外部 NEEDED_PREAUTH 1；请求 enctype 20 | 无外部连接/RPC |
| `enctype-recovery-observation.json` | 23002 | AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 外部连接 1、alice 认证 1、auth-conf 1 |
| `kdc-observation.json` | 22909 | 无 | 无外部连接/RPC |
| `kdc-recovery-observation.json` | 41983 | AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 外部连接 1、alice 认证 1、auth-conf 1 |
| `restart-pending-observation.json` | 63578 | 无 | 无外部连接/RPC |
| `restart-complete-observation.json` | 277511 | 外部 AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 外部连接 1、alice 认证 1；QoP 总数 2 与内部 observer 混合 |
| `rate-first12-observation.json` | 58038 | AS ISSUE 12、NEEDED_PREAUTH 12、NN TGS ISSUE 12 | 外部连接 12、alice 认证 12、auth-conf 12 |
| `rate-13th-observation.json` | 53394 | 无 | 无外部连接/RPC |
| `rate-recovery-observation.json` | 26227 | AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 外部连接 1、alice 认证 1、auth-conf 1 |

上述外部 alice 成功签发记录的 AS/TGS issued ticket/session 均为 enctype 20，
TGS 只指向 `nn/fixture.test@PRISENA.TEST`。NEEDED_PREAUTH 是独立记录的协商请求，
不漏计，也不当作第二次成功获取。

表中各窗口均无外部 ClientProtocol 调用、外部文件系统 audit 或 DataNode 事件，
atime 变化均为 0。长解锁和重启完成窗口各含内部 NN 身份的 735 次 `listStatus/getListing`；
integrity 窗口含服务重启后的内部 `getDatanodeReport`、`setSafeMode`、注册和心跳。
不能把这些内部活动归到应用，也不能把混合窗口的 QoP 总数当作外部握手结果。
这些结果不证明目录权限、数据读取或整个集群可用性。

## 新完成的防御性 fixture 观察

### 只提供 integrity：保护拒绝与恢复已观察

`integrity-switch.json` 确认 NameNode 切到 integrity。13:15:08 的实际 UI 为
`HDFS protection Check failed`，耗时 18 ms，原文原因：
“The NameNode handshake failed under the required mutual GSSAPI/auth-conf policy. No compatibility fallback is tried.”

观察器自身需要 privacy，因此窗口在正常 privacy 基线处开始，涵盖切换、应用
Check 和恢复 privacy 后的观察。`integrity-observation.json` 中的
`negotiatedQop.auth-conf=2` 是没有来源细分的总数，且窗口包含内部服务重启活动；
**不能据此声称外部客户端协商成功，或把这个总数当成降级成功/失败的独立证明。**
该窗口只有一条外部连接，authenticatedClients 仅列内部 NN/DN 身份，没有 alice。

`integrity-restore.json` 确认恢复 privacy。独立 recovery 窗口中，13:15:36
Check verified（14 ms，票据到期 13:16:36），20/32 B、acceptor false、
auth-conf/AP-REP verified true；服务端有外部 alice AS/TGS 与单次 auth-conf。

### no-enctype20：安全拒绝；应答元数据纠正原预期

`enctype-switch.json` 确认 alice 被改成仅 `aes256-cts-hmac-sha1-96`、kvno 2。
13:15:57 UI 实际为 **`HDFS protection Check failed`**（3 ms），原因是
“The Host authentication exchange could not complete under the selected policy.”
这与原预期的 **environmentPolicy / enctypePolicy** 不同；后续非秘密应答元数据
已解释该差异，不能改写最初 UI，也不能写成 EnvironmentPolicy 分支已通过。

29695 ms 协议窗口只有一条外部 `AS_REQ / NEEDED_PREAUTH`，请求 enctype 20，
没有 ISSUE、TGS 或 NN 连接。后续 credential-free offer probe 分别记录：

| 应答元数据 | 正常配置 | no-enctype20 配置 |
| --- | --- | --- |
| errorCode / eDataPresent | 25 / true | 25 / true |
| padataTypes | `[136, 19, 2, 133]` | `[136, 133]` |
| PA-ETYPE-INFO（11） | absent / null | absent / null |
| PA-ETYPE-INFO2（19） | present / `[20]` | absent / null |

旧 probe 的 `[]` 混淆了“没有 11/19 提示”和“存在且为空的列表”。本次实际 KDC
应答是前者，没有足够的算法提示让生产客户端把拒绝精确归为 enctype policy；
当前 Protection / generic authentication 是保守的安全拒绝，既没有成功取票，
也没有回退算法或接通 NameNode。**不改生产 Rust 来迎合旧 probe 的错误预期。**
该场景记录为安全拒绝及恢复已观察；明确 environmentPolicy/enctypePolicy 分类的
其他输入形状不由此获得验收。探针元数据观察不计入应用 Check 的获取预算。

`enctype-restore.json` 确认回到 baseline：alice/bob 均 enctype 20、kvno 1。
13:16:30 显式 recovery Check verified（14 ms，票据到期 13:17:30），
20/32 B、acceptor false、auth-conf/AP-REP verified true；独立协议窗口有正常外部
AS/TGS 与 auth-conf。`offer-restore.json` 也确认元数据探针后回到 enctype 20、
kvno 1 的 baseline。最初的 UI 分类差异作为调查经过保留。

### KDC 停止：网络拒绝与恢复已观察

`kdc-switch.json` 确认 KDC stopped。13:16:53 UI 为
`HDFS network Check failed`（2 ms），原因是
“The Host authentication exchange could not complete under the selected policy.”
22909 ms 观察窗口没有 KDC 记录或外部 NN 连接；这不宣称测量了全部 TCP 尝试，
也不宣称已有自动退避/重试的应用路径。

`kdc-restore.json` 确认 KDC running。13:17:26 recovery Check verified
（15 ms，票据到期 13:18:26），20/32 B、acceptor false、auth-conf/AP-REP verified
true；独立协议窗口有正常外部 AS/TGS 与 auth-conf。

## 重启、KDC 预算与展示

重启后的成功 Check 在 13:19:00 记录，票据到期 13:20:00；保护状态回到
Master password / protected / Unlocked，同一
`revision.6e515898c4a27bd24af25398e03eb4ce`，20/32 B、acceptor false、
auth-conf/AP-REP verified true。UI 总耗时 19.47 s 包含 native 解锁等待。
`restart-complete-observation.json` 与先前 pending 观察共享起点，因此包含中途
observer 的内部 NN 登录和 735 次 getListing；QoP 总数 2 不能全部归到应用。

显式 Check 预算记录为：

- **前 12 次**：12 次明确点击均 verified，首个 13:22:54，最后 13:23:20；
  每次耗时 12–17 ms。58038 ms 窗口记录 12 个外部 AS ISSUE、12 个
  NEEDED_PREAUTH、12 个 NN TGS ISSUE、12 个外部 NN 连接与 12 次 auth-conf。
  这是 12 次获取，不能把 24 条 AS_REQ 误算为 24 次获取。
- **第 13 次**：13:23:44 显示 `HDFS Check reached a limit`，原因是
  “The credential acquisition budget is busy or exhausted. Wait until the next allowed Check.”
  下一次允许时间 13:23:54，elapsed 0 ms，Check 禁用，界面说明
  “No retry runs automatically.” 53394 ms 窗口没有外部 KDC/NN 活动。
- **到期**：按钮重新启用，仍保留之前的限速结果，没有自动 Check。
- **手动恢复**：13:24:36 verified，13 ms，票据到期 13:25:36；20/32 B、
  acceptor false、auth-conf/AP-REP verified true；26227 ms 独立窗口恰有一组
  外部 AS ISSUE / NEEDED_PREAUTH / NN TGS ISSUE 和一次 auth-conf。

这验证 HD-3 显式获取的有限预算与恢复，不验证尚未实现的 HD-6 浏览排队或
HD-7 自动校准预算。

本轮实际展示观察为 **System、大窗口**：Master 保护状态、Check 成功证明、
动作控件、长 SPN 与 Revision 换行均可读；没有记录窗口精确 logical 尺寸。
本轮未执行完整 appearance × size × keyboard × VoiceOver 矩阵，不能将先前
Default key 的展示结果算作本轮 Master 矩阵。

## 结束与清理

`ui-observations.json` 记录 Cmd-Q，工具确认 App 已退出；隔离的
master-password 测试 profile 保留，未读取或导出 vault 内容。

`fixture-down.json` 记录容器退出码 **0**，NN/DN/KDC 停止，
`containerAbsent`、`labelledVolumesAbsent`、`stateAbsent`、`keytabsDeleted`
及 `clean` 全部为 **true**；18088/18020/19868/19866 均已释放。
fixture 的非秘密观察保存于 `fixture-observations/`。这里的 keytab 删除指 fixture
导出的文件；**不声称保留的测试 vault 中的凭据也被删除**。

`defaults-restored.json` 确认 `prisena` defaults domain 的原有窗口 frame 和
Inspector attached-height 两项已恢复。本轮清理使用自己的记录，不沿用上轮
Default key 会话的 `clean: true`。

## 随本记录修复的 fixture 探针

`acceptance.py` 的 `kdc_probe` 现在按 PA 类型分别记录 ETYPE-INFO（11）和
ETYPE-INFO2（19）的 presence 与 offers，缺失为 `null`，显式空列表为 `[]`。
原无凭据 AS-REQ、仅请求 enctype 20、64 KiB 应答上限及现有调用方式保持不变；
输出不包含原始 METHOD-DATA、salt 或 cookie。README、fixture 历史记录的更正
和验收清单同步说明这个区别，以及 integrity 混合窗口的观察限制。

真实应答形状由本轮临时有界元数据探针确认；它在应用观察窗之外运行，
12 项离线自检通过，不读取 vault/keytab。仓库修复随后用实际 `kdc_probe` 的
fake-socket 单元测试验证：缺失提示的用例在旧实现报 `[] is not None`，
修复后 **8 项测试通过**，覆盖缺失/显式空/20/legacy 两种提示、无敏感输出及
超限应答在读取 body 前拒绝：

```sh
python3 -I -B spikes/hdfs-app-acceptance/test_kdc_offer.py -v
```

这次修复只涉及 fixture 探针和文档，没有修改应用 Rust、前端、wire 或构建选择；
因此上面的原生证据仍绑定 `2d5e68a9` 的既有 App/Worker，而非声称重新构建过它们。

## 未执行范围与验收边界

- Master 模式下 kvno 轮换后替换 keytab 并清除 AuthPaused、错误密码及其他
  vault 场景没有独立记录；不能据本次正向导入和锁定/重启流程称完整 vault 验收通过。
- 错误 SPN、Master 模式的旧 key AuthPaused，以及其他 B-HD2 输入未在本轮记录。
  no-enctype20 的安全拒绝不代替明确 environmentPolicy 分类的独立用例。
- 本轮 Local 回归和 legacy 对照未重跑，完整展示矩阵未执行；先前证据仍只绑定
  各自的源码、制品和 Default key 模式。
- C1/WP-H2、HD-6 应用浏览、HD-7 自动校准、HDFS Reader/Open/Preview/SQL、
  WP12 原生验收及 WP-F/WP-L 默认切换门保持未关闭。

本记录完成的是上面逐项列出的 Master password 原生子集和本轮清理。未执行
项目继续明确保留，不将计划、实现或先前运行的结果转换为本轮通过。
