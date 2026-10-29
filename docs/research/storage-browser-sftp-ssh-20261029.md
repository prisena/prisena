# SFTP / SSH 对通用存储浏览器分层的约束

调研日期：2026-10-29。本文补充[通用存储浏览器设计](storage-browser-design-20261029.md)，仅记录一手资料与设计建议；不选择依赖，不宣布 SSH/SFTP 已实现，不修改凭证、远程执行或源准入政策。外部链接于本日查阅，`master` / `latest` 页面是查阅时资料，未来采用时仍须固定版本、检查源代码和完成 native 验收。

## 1. 结论：把 SSH 连接与文件系统能力分开

建议未来用户所说的“SSH 文件浏览”首先落成 **SFTP over SSH**：SSH 负责服务端身份、用户认证和加密通道；SFTP 负责目录与文件操作；Host Browser 负责观察、缓存、更新与恢复。不要将通用存储接口命名为 SSH 文件系统，也不要以远端 `ls`/`find` 输出解析作为基础枚举协议。

SSH 标准允许同一传输连接上复用多个 channel；SFTP 通常作为 session channel 中的 subsystem 运行。它与 shell、端口转发是不同用途，获准使用 SFTP 不应隐式打开其他用途。[RFC 4254 §5、§6.5](https://www.rfc-editor.org/rfc/rfc4254.html#section-5)、[Paramiko SFTPClient](https://docs.paramiko.org/en/stable/api/sftp.html#paramiko.sftp_client.SFTPClient)

建议职责如下，名称只是设计草案：

| 层 | 对外责任 | 不应混入的责任 |
| --- | --- | --- |
| Connection / Trust / Credential | 非秘密连接配置、服务端信任记录、取得合法凭证与授权租约 | 目录定时器、格式识别 |
| SSH transport driver | 协商算法、认证、channel/窗口、连接健康与关闭 | Explorer 节点 ID、湖仓版本 |
| SFTP namespace adapter | 有界枚举、元数据事实、探测、持有与释放 handle | 全局目录排序、伪造稳定版本、后台无限重试 |
| Host Browser | 共享观察、有界缓存、按目录增量、自动校准、请求公平性 | SSH 私钥、shell 命令、已打开 Session 的 Revision |
| Source admission / reader | 显式 Open 的来源授权、范围读取与证据保证 | 将浏览成功自动升级为 Query/湖仓读取资格 |

这是横向可组合的层次，不是要求 Local、S3、HDFS、FTP 都套用 SSH 的连接模型。原生 HDFS 路线继续由其 ADR 管理；SFTP 也不是通过 SSH 隧道执行 HDFS CLI。

## 2. 协议能力：必须从协商结果建立，而不是从名称推断

OpenSSH 明确实现 SFTP v3，即 `draft-ietf-secsh-filexfer-02`，并通过单独扩展增加功能；该文档是历史 Internet-Draft，不是已发布的 SFTP RFC。不能把后来 draft 中的字段、锁或通知能力当作所有 OpenSSH 服务端的基础功能。[OpenSSH specifications](https://www.openssh.org/specs.html)、[OpenSSH PROTOCOL](https://github.com/openssh/openssh-portable/blob/master/PROTOCOL)

基础 v3 的关键事实很小：目录由 `OPENDIR` 得到 handle，多次 `READDIR` 得到条目，最终 `CLOSE`；文件 `READ` 带 offset 与 length；基础属性用 flags 表示哪些字段存在；`STAT` 与 `LSTAT` 的链接行为不同。协议没有给出目录快照、跨连接目录恢复 token、通用持久 object ID 或条件版本读取保证。[SFTP v3 draft §5、§6.4、§6.7–6.8](https://www.ietf.org/archive/id/draft-ietf-secsh-filexfer-02.txt)

据此建议能力记录至少包括：

- `enumeration = stateful_handle`，另列服务端排序与一致性保证；没有充分证据则记为未知。
- `resume_after_reconnect = false`；Host 的 UI cursor 可以 opaque，但其内部引用的是本连接上的枚举租约，不是可持久化页 token。
- `metadata = optional facts`，保留实际字段与时间精度；不能把缺失的大小、mtime、类型填成有意义的零值。
- `read = offset` 与 `revision_guard = unavailable/verified extension` 分开；能 seek 不代表能在读取时验证对象未变化。
- `change_source = none` 为普通 SFTP 默认；扩展只有在明确支持并测试其语义后才增加能力。

OpenSSH `limits@openssh.com` 可报告 packet/read/write 长度和 open-handle 上限；它必须经过扩展协商，零值也不是无限资源承诺。客户端仍要有自己的限制。[OpenSSH PROTOCOL §4.8](https://github.com/openssh/openssh-portable/blob/master/PROTOCOL)

## 3. 高性能枚举：异步、分页和有界内存是三个不同问题

公开库证明可以做增量枚举，也显示高级便利 API 的危险：Rust `ssh2::Sftp::readdir` 返回整个目录的 `Vec`，而 `opendir` 后的 `File::readdir` 逐项返回。前者不能直接放入大目录首屏路径。[ssh2 Sftp API](https://docs.rs/ssh2/0.9.6/ssh2/struct.Sftp.html)、[ssh2 File API](https://docs.rs/ssh2/0.9.6/ssh2/struct.File.html)

Paramiko 的 `listdir_iter` 允许有界 READDIR read-ahead；列表次序任意，一次回复可能包含多项。libssh2 的 `readdir_ex` 文档还提示固定 filename buffer 可能截断名称，`longname` 格式并非协议结构。[Paramiko listdir_iter](https://docs.paramiko.org/en/stable/api/sftp.html#paramiko.sftp_client.SFTPClient.listdir_iter)、[libssh2 readdir_ex](https://libssh2.org/libssh2_sftp_readdir_ex.html)

因此适配器应做到：

1. 首批条目可立即发布，但全局排序不能由局部页排序冒充。页面容量与协议响应容量分开建模；服务端不会按 UI 的 100 条需求精准回包。
2. 对包长、解码条目数、名称字节、在途回复与剩余条目缓冲分别定界。检测到非法或无法完整表达的名称时明确失败，不用截断后的名字访问对象。
3. 原始名称与显示文本分开；跳过 `.`/`..`，拒绝不合法的子项路径形状，避免客户端拼接将服务端返回名称解释成越界路径。原始名不可因 lossy UTF-8 显示发生碰撞。
4. 优先利用 READDIR 的属性。只对必要可见项补取 `LSTAT`/探测；不要为了每行大小或图标再发一次请求。
5. 每个枚举 handle 有所有者、connection epoch、预算和空闲期限。回收或断线后以 reset/reconcile 恢复；不通过名字、旧位置或重放次数伪造续页精确性。
6. 请求窗口随 RTT、服务端限额、在途字节预算调整。并行度是测量参数，不能照抄某客户端默认值。

OpenSSH 服务端源码实际持有 `DIR *`，以 `readdir` 返回一批结果并取得其属性，没有先建立目录事务快照。其 handler 列表也没有目录变更订阅。因此“普通 OpenSSH SFTP 自动更新需客户端校准”是对协议与实现的推论，而非协议提供的推送承诺。[OpenSSH sftp-server.c：process_opendir/process_readdir、handlers](https://github.com/openssh/openssh-portable/blob/master/sftp-server.c)

## 4. 范围读取与 Revision：元数据相同不能证明相同内容

SFTP offset read 适合按需读取文件头、footer 和范围数据，但 UI 浏览指纹不能升级成源 Revision。基础属性没有可移植 inode/generation/ETag；size 与秒级 mtime 相同仍可能是内容改写或同名替换。属性字段及时间单位的依据是 [SFTP v3 draft §5](https://www.ietf.org/archive/id/draft-ietf-secsh-filexfer-02.txt)。

建议普通 SFTP 浏览以 Host 展示 ID + 原始父子路径关联条目，rename 缺乏身份配对证据时按删除/新增。`fstat` 前后校验只能提高变更检测，不能证明中间没有改写；持有 handle 也不等于不可变快照。若未来格式读取要求强版本保证，应在独立 Source admission 中确定可接受的 immutable snapshot、受控副本或其他经验证机制；不能由通用 Adapter 默默降级保证。

通过 pipeline 增加吞吐会增加内存与取消后的未完成工作。rclone 文档明确把每文件 outstanding requests 与高延迟吞吐、内存联系起来；这只是调优依据，不是本项目的实测结果。[rclone SFTP concurrency](https://rclone.org/sftp/#sftp-concurrency)

## 5. 同步：正常使用无需刷新，但不承诺远端实时事件

普通 SFTP Adapter 应进入 Host 的自动 reconciliation 路径：当前可见和展开目录优先，稳定目录退避，恢复前台/网络后自动校准。目录 mtime 可以是提示，不能作为“子文件内容均未变化”的完整证明；只 stat 已知条目又无法发现新增项。

完整遍历仍是 mixed-time 观察。未扫到末尾、失败、取消、达到预算都不能把未出现的旧项删掉；检测到旧项缺失时可以定点复查或下一轮确认。UI 要表达部分覆盖、最近完整校准时间和离线/授权状态。这些是 Browser 的协议，FTP、HDFS 无 feed 模式与对象存储也应复用。

有服务端变更日志或额外 agent 时可以加速，但应接入单独的 `ChangeSource` 能力，定义游标、断档、重放和权限。通过 SSH 运行 `inotifywait`/自建 daemon 涉及远程执行、部署、生命周期和新权限，属于另一个明确选择的产品能力，不是 SFTP 的默认 fallback。本次研究没有授权或执行任何此类操作。

## 6. 服务端信任、用户凭证与链接范围是不同边界

### 6.1 信任记录不能藏在连接重试里

OpenSSH 的 `StrictHostKeyChecking=ask/yes` 将未知主机与已知主机密钥变化分别处理；`accept-new` 也不会接受已知主机的密钥变化。libssh2 提供 host + port + key 的 known-host 比对接口。[OpenSSH ssh_config](https://man.openbsd.org/ssh_config#StrictHostKeyChecking)、[libssh2 knownhost_checkp](https://libssh2.org/libssh2_knownhost_checkp.html)

建议 Prisena 的 SFTP 连接有独立、可审计的 host trust 状态，至少区分未信任、匹配、发生变化和验证失败。信任绑定 endpoint、端口、被认可的 key/CA 与 trust revision；密钥变化应停止新连接并让用户核对，不能以自动刷新为由静默重新信任。首次接受信任需要清楚展示指纹与依据。不要让“用户认证成功”代替“服务端身份可信”。这是未来设计要求，不是已落地的设置。

rclone 是有用的对照：其文档给出 known_hosts/pinning 路径，也注明默认可不验证 host key，部分功能会尝试远端 shell。Prisena 应借鉴能力拆分，不能照搬这些默认值。[rclone SFTP host key validation / shell access](https://rclone.org/sftp/#host-key-validation)

### 6.2 认证方法是扩展点，不是现有凭证政策的例外

SSH 客户端可以提供 password、public key、keyboard-interactive、agent 等入口；`ssh2::Session` 公开了相应方法。[ssh2 Session authentication API](https://docs.rs/ssh2/0.9.6/ssh2/struct.Session.html)

建议接口能表达多轮 challenge 与显式 credential lease，但初期支持哪些方法另行决定。密码、私钥和私钥口令仍须通过 native 输入及获准的 vault 路径；主界面只收非秘密配置。agent socket、自动读取 `~/.ssh/config`/默认私钥、系统 Keychain 或环境来源不是已经获准的 credential source，不能因库默认支持而自动启用。当前规则见[Credential Vault](../CREDENTIAL_VAULT.md)。

Vault Lock 只限制后续获取；不自动撤销已经发放的任务凭证。连接复用要明确其与 credential lease、Connection Revision 的生命周期，不能把长期共享的已认证连接变成绕过每个新消费者授权的入口。密码认证、agent 签名和 keytab 等不同来源的具体续期语义由各自 policy/adapter 负责，Browser 只处理类型化状态。

### 6.3 客户端 path containment 不是服务端沙箱

`LSTAT` 不跟随最后的链接，`REALPATH` 返回解析结果，但“检查路径再 Open”之间仍有竞态。基础 v3 不能表达本地 `openat` + descriptor-relative no-follow 的完整约束；OpenSSH `process_open` 的实现使用服务端 path open。前者是协议能力推论，后者可见[OpenSSH 源码](https://github.com/openssh/openssh-portable/blob/master/sftp-server.c)。

建议默认将 symlink 显示为独立类型，不递归追踪，不根据其目标猜格式。即使如此，中间目录替换仍需记录真实限制。若产品要承诺远程根之外绝不可访问，必须依靠服务端强制 namespace 限制或另行验证的能力，不能只用字符串前缀检查。OpenSSH 提供服务端 `ChrootDirectory` 和 `internal-sftp` 组合，属于管理员配置；客户端选择目录本身不会创建该隔离。[OpenSSH sshd_config](https://man.openbsd.org/sshd_config#ChrootDirectory)

## 7. 连接、并发与取消：共用连接不等于共用所有权

Rust `ssh2` 的 `Session` 及派生对象内部共享 Mutex；阻塞读会阻塞同 Session 的其他调用。其文档要求并发使用独立 Session 或 nonblocking mode。给每个调用套 `spawn_blocking` 不会消除底层锁竞争。[ssh2 Session threading contract](https://docs.rs/ssh2/0.9.6/ssh2/struct.Session.html)

建议 driver 独立拥有连接状态机和协议 I/O，Host Browser 不持有目录/Root 锁等待网络。连接池按 endpoint、认证主体、Connection Revision、trust revision、传输配置分区；每个租约仍独立验证范围。列举与读取按任务计数，观察者只通过合法共享拿到投影，不共享 opaque authority。

这里的池和共享 channel 是待验证的设计能力，尚未允许跨操作复用认证。初始保守实现可将复用限制在单次已授权操作内；若以后允许跨操作复用，还须明确新的授权检查、凭证/信任生命周期和取消隔离。分区键是必要条件，不是准入证明；这些可能性不改变 HDFS 现有逐操作 token 和不跨操作缓存认证的政策。

SSH 有 channel flow control 与 close 握手；channel EOF 并不等于释放 channel，关闭共享传输则影响全部 channel。[RFC 4254 §5.2–5.3](https://www.rfc-editor.org/rfc/rfc4254.html#section-5.2)

据此定义两阶段取消：先停止排队、禁用旧结果发布，再由 driver 排空或隔离已发送请求并关闭不再使用的 handle。基础 SFTP 请求集合没有通用单请求取消操作；不能把 Rust future drop 当作远端取消确认。[SFTP v3 draft §3、§6](https://www.ietf.org/archive/id/draft-ietf-secsh-filexfer-02.txt)

排空应有 deadline；协议状态无法恢复时 retire 受影响 channel/connection，并向其余合法使用者发布可恢复失效。不要因一个折叠目录的取消直接断掉所有任务的共享 SSH 连接。实际在途字节、handle 和工作槽在完成或关闭前继续计费，避免“UI 已取消”造成资源预算漏算。

## 8. Rust 候选：可做验证，不在本次选型

| 候选 | 一手资料支持的事实 | 后续必须验证 |
| --- | --- | --- |
| `ssh2` / libssh2 | 可持有 SFTP 目录 handle；公开认证与 known-host 接口；有共享 Session 锁约束 | 原生依赖供应链/打包、nonblocking 状态机、取消 drain、边界解码 |
| `russh` + 独立 SFTP client | `Handler::check_server_key` 默认拒绝，信任判断由应用实现；SSH 与 SFTP 可以分层 | 具体 SFTP 实现的流式枚举、全包分配、窗口与取消；不能凭 async 名称推断有界 |
| `openssh-sftp-client` | 项目声明 Rust/Tokio SFTP v3 客户端并列出所支持扩展 | 下层 transport 的实际选择、生命周期与资源上限；并非一个包即具备应用认证/信任策略 |

来源：[ssh2 0.9.6](https://docs.rs/ssh2/0.9.6/ssh2/struct.Session.html)、[russh Handler](https://docs.rs/russh/0.65.0/russh/client/trait.Handler.html)、[openssh-sftp-client 官方仓库](https://github.com/openssh-rust/openssh-sftp-client)。这里的版本是本次 API 查阅版本，未作发布状态、漏洞、许可证或依赖图完整审计。

## 9. 用于通用层验收的 SFTP 场景

以下为建议测试，没有在本次执行：

- 10 万/百万项目录首屏、继续浏览、取消、页回收；高 RTT 下比较 serial 与有界 read-ahead 的请求数、首屏时间、内存和 CPU。
- 目录响应超大、名称超长/非 UTF-8/非法分隔符、属性缺失、类型未知，不允许碰撞、截断访问或伪造元数据。
- 列举时新增、删除、同名替换、重命名；断线后旧 cursor 必须失效，后台恢复不能重复或永久遗漏条目。
- 认证失败、host key 变化、网络抖动、服务器 handle 上限、channel window 停滞；保持可见旧内容并精确标注状态。
- 一目录取消不影响另一合法任务；等待 drain 和超时 retire 后实际 handle/字节/槽预算归零。
- symlink 与中间目录竞态；证明真实 containment 限制，不把客户端选定目录当成服务端隔离。
- 文件 size/mtime 不变但内容替换、打开后原地修改；Source admission 不可把弱指纹当强 Revision。
- `_delta_log`/`metadata` 候选标记按预算更新；识别不发 shell 命令，不因候选命中而启用尚未实现的 remote table Open/Query。

通用层应由这些差异驱动：**统一观察和恢复协议，保留每个协议的 continuation、信任、范围、元数据与一致性强度。**
