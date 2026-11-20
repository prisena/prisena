# HDFS Connection Check：限定范围的原生验证（2026-11-02）

**状态：HD-3 在公开 Default key 模式下的原生导入、Check、重启复读、同一 keytab 替换、认证暂停与显式恢复已观察通过；legacy 拒绝对照与本轮 fixture 清理也已完成。** 用户亲自选择并确认了 **Default key**，界面中的弱保护警告可见。这不是 Master password 模式的验收，也不关闭 C1、WP-H2、HD-6、Reader 或默认路径切换门。

本轮在用户解锁 Mac 后进行。此前锁屏而未执行的历史仍保留在
[接续验证记录](storage-browser-resume-verification-20261102.md#原生验收的实际边界)，不改写为通过。
范围依据是[执行计划 HD-3](storage-browser-execution-plan-20261029.md)、
[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
与 [HD-8 原生清单](../../spikes/hdfs-app-acceptance/LOCAL_ACCEPTANCE_HDFS_DRAFT.md)中的 B-HD1、B-HD17、B-HD18；只记录当前实现和实际执行的子集。

**后续证据：** 同日另有独立的 [Master password 原生记录](hdfs-connection-check-master-native-verification-20261102.md)，
绑定 `2d5e68a9`，覆盖其实际执行的导入、锁定/解锁、重启、拒绝/恢复和预算子集。
下面的 Default key 结论、未执行项与清理只描述本轮历史，不由后续结果回写。

## 来源与制品

非秘密原始记录位于本机 `/private/tmp/prisena-native-unlocked-20261102/`：
`observations.json`、`artifacts.json`、`artifacts-fixed.json`、`artifacts-legacy.json`、`environment.json`、
`worker-description.json` 及下表列出的 `*-observation.json`。
本文件没有收录 vault、keytab、密码、票据或其内容。

| 轮次 | Git commit | Host executable SHA-256 | 工作树 |
| --- | --- | --- | --- |
| 首轮 | `e2c9bdd4e119049da3be8f25cf351be8a4fd184b` | `b7724070dc13710214d62cf2421c3df46a007f5036bf551cae3f387fb7f114c1` | artifact 记录的 status 为空 |
| 设置 Revision 修复后 | `af400f5bf9eb0b741d60d1abd305db020c46af6f` | `f34af0261239bd64c062e75b4ed94eff17ccb6b93c88447e9e6f6ebf510408d2` | `clean: true` |
| Legacy 对照 | 同一 `af400f5b` 代码 | `a875743501545810239dbfc72013ba97bfea169eebe76675a9d22dc121c5fd0f` | 仅测试包启动环境切为 `PRISENA_STORAGE_BROWSER_LEGACY=1` |

三个产物的 `prisena-default-worker` SHA-256 相同：
`bd0033586ca0d20fe0ecbf4af7c104ce81915144ffaf228e0681341c02ea3c22`。
首轮产物位于 Tauri `target/debug/bundle/macos/Prisena.app`，使用独立 identifier
`app.prisena.sb-resume-hd3-20261102` 和 `PRISENA_STORAGE_BROWSER=1`。

本轮环境另行记录为 macOS **27.0.1（26A434）/ arm64**，构建选择
`build-configs/default.json`，fixture 镜像为
`sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`。
对实际 bundled Worker 在空环境中执行 `--describe` 得到 build
`01458e2555e4e116`、协议 `prisena-worker-protocol-v3`，插件只有 `parquet`。
以下表格分别绑定观察来源，不把首轮 Local 回归算作修复后重新执行。

## 导入、Check 与恢复

测试身份为 `alice@PRISENA.TEST`，realm `PRISENA.TEST`，NameNode SPN
`nn/fixture.test@PRISENA.TEST`。首个 Check 的完整面板记录为：应答 KDC 序号
**1**、enctype **20**、密钥长度 **32 B**、acceptor subkey **false**、
auth-conf **true**、AP-REP verified **true**。重启后再次记录的保护字段相同。
无 acceptor subkey 是合法的实际观察，不能改写为 true；其机制边界见
[HDFS Connections](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_CONNECTIONS.md#mount-configuration-checks-and-opt-in-manual-browsing)。

| 步骤 | UI 观察（Asia/Shanghai，2026-11-02） | Revision / 结果 |
| --- | --- | --- |
| 首轮取消 | `HDFS Check canceled`；9.17 s | `revision.5f8d58c28a097651738f3adf79f166de`；无外部 KDC/NN 活动 |
| 首个成功 Check（`e2c9bdd4`） | 10:49:39；到期 10:50:39；16 ms | `revision.e5a184c4999dfa70936725bb40801873`；认证与保护 verified |
| 退出重启后复读（`af400f5b`） | 10:56:46；到期 10:57:46；15 ms；仍是 Default key 模式 | 同一 `revision.e5a184c4999dfa70936725bb40801873`；verified |
| 用户重新导入同一 fixture keytab | 11:10:01；13 ms；键盘触发 Check | 新 `revision.3a9d2d971286608dca891a3dbfc9cd51`；verified |
| 认证暂停 | 11:14:13，`PREAUTH_FAILED`；下一次允许时间 11:15:13 | Check 立即禁用；显示 60 s 等待 |
| 服务端恢复后的显式 Check | 11:17:28；13 ms | verified；原始摘要未单独重复记录 Revision 或到期时间 |

导入阶段本身没有访问 KDC 或 NameNode。认证失败窗口为 **161679 ms**：
只有一次 `PREAUTH_FAILED`，没有自动重试；窗口内同时记录了一次
`NEEDED_PREAUTH`，不能把它漏掉或当成另一次认证失败。随后由显式 Check 恢复。
这证明这一实际暂停窗口，不是完整的 12 次/分钟预算或所有错误类别矩阵。

### 外部协议观察

| 原始 JSON | 外部 KDC | NameNode | 窗口 ms |
| --- | --- | --- | ---: |
| `import-observation.json` | 无 | 无外部连接或 RPC | 203187 |
| `cancel-observation.json` | 无 | 无外部连接或 RPC | 83439 |
| `check-first-observation.json` | AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 连接 1、alice 认证 1、auth-conf 1 | 140776 |
| `check-restart-observation.json` | 同上 | 同上 | 62665 |
| `check-replaced-observation.json` | 同上 | 同上 | 224011 |
| `auth-paused-observation.json` | NEEDED_PREAUTH 1、PREAUTH_FAILED 1 | 无外部连接或 RPC | 161679 |
| `recovered-observation.json` | AS ISSUE 1、NEEDED_PREAUTH 1、NN TGS ISSUE 1 | 连接 1、alice 认证 1、auth-conf 1 | 189441 |
| `legacy-observation.json` | 无 | 无外部连接或 RPC | 368519 |

四个成功窗口的 AS/TGS issued ticket/session 均报告 enctype 20，TGS 只指向
`nn/fixture.test@PRISENA.TEST`。上述每个窗口均无外部 ClientProtocol 方法调用、
无 alice 文件系统 audit 项、无 DataNode 事件，且 atime 变化为 0；
`sendHeartbeat` 是 fixture 内部 DataNode 的活动，不算应用 RPC。
因此 Check 证明的是 NN 认证与保护，不是目录权限、数据读取或集群可用性。

## 实际发现与修复复验

首轮 `e2c9bdd4` 中，切换外观会推进共享 Settings Document Revision，
Connections 却保留旧 revision。随后新开的 HDFS Edit Access 在进入 native
sheet 前失败；刷新并关闭/重开后才能继续。

[修复 #967](https://github.com/prisena/prisena/pull/967) 的 `af400f5b` 订阅已验证的 Application Settings 变化，刷新 Connections
投影，同时保留已经打开草稿的 OCC 和进行中 Check 的任务身份。实际重启修复版后，
从 Light 切到 Dark，再新开 Edit Access，第一次保存就进入 native keytab
sheet，没有旧 revision 拒绝。用户随后选择同一 fixture keytab，新的 Connection
Revision 与成功 Check 记录如上。这里记录的是该原生复验，不推定所有并发顺序。

## Local 回归与展示范围

首轮 `e2c9bdd4` 的普通 Local 回归使用 `test-data/prisena-demo.parquet`
（346300 B）：**6000 行、12 Row Groups**；Preview 为 0–49 / 6000、13/13 列。
`SELECT COUNT(*) AS n FROM data` 返回 **6000**，Run 1 为 Succeeded，48 ms；
关闭 File 后 Run 仍保留。这不是 HDFS 文件读取。

展示观察包括：启动时 System、大窗口下 Dark/Light 的 HDFS 详情和弱保护警告
可读，焦点环可见；Dark 的 **400×270 logical** 窗口（截图 800×540）能通过滚动
到达关键控件，Check 焦点可见且 Return 实际执行成功；System 选择可用 Space
和 Escape 操作。Legacy 的 System 最小窗口也观察到禁用 Check 与可用 Edit Access，Tab 跳过禁用 Check。未执行 system/light/dark × 所有尺寸/控件的完整交叉矩阵，
未记录完整 VoiceOver 流程。B-HD18 只覆盖这些实际观察；HD-6 的 Root Check
和 Explorer 不在本轮实现范围。

## Legacy 对照与清理

同一隔离 profile 以 legacy 环境重启，已保存的 HDFS Connection 仍存在，状态为
`unchecked`。界面说明当前路径不提供 HDFS 认证、浏览和文件打开，Check 按钮禁用；
Edit Access 可用并显示原有 realm、principal、KDC/NN/DN 配置，取消草稿后保持不变。
键盘 Tab 跳过禁用 Check。整个 368519 ms 观察窗口无外部 KDC/NN 活动、无 DN 事件。
这记录 B-HD17 的实际 UI 与静默子集，不证明尚未实现的 HD-6 浏览入口。

应用会话经 Cmd-Q 结束，随后不再持有该测试 profile 的 settings lock。
`fixture-down.json` 记录容器退出码 0、NN/DN/KDC 正常停止、容器及私有状态不存在、
导出 keytab 删除、18088/18020/19868/19866 端口释放，`clean: true`。
结构化观察另保存在 `fixture-observations/`。已恢复本轮开始前的 Prisena 窗口偏好；
隔离测试 profile 保留，其中只有本次虚构 Connection 与其 Default key 模式下的测试凭据，
未收录到仓库或证据中。没有清理或改动日常 profile。

## 未关闭的门
- **Master password 模式：未执行。** 用户确认的是公开 Default key，弱保护警告
  可见；B-HD1 的 master-password 清单以及更广的 vault 验收仍未完成。
- 完整外观/键盘/VoiceOver 矩阵、其他 B-HD2 负向配置与完整 KDC 预算矩阵未执行。
- C1/WP-H2、HD-6 应用浏览、HD-7 自动校准、HDFS Reader/Open/Preview/SQL、
  SFTP/FTPS Open Copy 原生验收和 WP-F/WP-L 默认切换门均不由本记录关闭。

本轮证据只覆盖上面列出的源码、制品、Default key 模式与单一测试身份上的
实际操作；未记录的字段或场景保持未知或未执行。
