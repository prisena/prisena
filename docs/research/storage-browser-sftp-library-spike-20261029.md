# SFTP over SSH 只读浏览：Rust 库选型原型（WP10a-0）

日期：2026-10-29。状态：**原型结论，待 owner 选定（D6）**。本文不是 ADR、依赖采用或已实现能力。根 `Cargo.toml`/`Cargo.lock` 与任何 workspace crate 都没有改动；原型在 [`spikes/storage-browser-sftp/`](../../spikes/storage-browser-sftp/README.md)，不进入 Cargo workspace，有自己的锁文件。

- **D6 已定的规则**（[执行计划](storage-browser-execution-plan-20261029.md)第 2 节，2026-10-29 结论）：认证只用 vault-static 的私钥（可带口令）和密码；不用 ssh-agent、不读 `~/.ssh/config`、不读 known_hosts 文件、不自动发现私钥；首次信任须显式确认 host key 指纹，之后的变化停止连接；SSH 文件浏览只指 SFTP subsystem。本文只回答“用哪个 Rust 库实现”。
- **前序资料**：[SFTP/SSH 约束调研](storage-browser-sftp-ssh-20261029.md)、[完整设计](storage-browser-complete-design-20261029.md)第 3、5、6.2、6.4、7、10、11、13、14、16 节、WP10a/WP10b 卡片。
- **证据类别**：每条结论标注一类。【宣称】协议文本或库文档；【源码】读客户端实现（注明 crate 版本、文件与行号，指发布到 crates.io 的归档）；【协商】与服务端协商的结果；【实测】本原型对容器化 OpenSSH 10.3p1 的实际运行，原始输出在 [`results/`](../../spikes/storage-browser-sftp/results/)。原型实测属于“协议库证明”，不是原生应用验收，也不是性能 SLA。

## 1. 推荐

**推荐候选 B：以 russh 0.65（关闭默认特性，只开 `ring` 与 `rsa`）作为 SSH 传输层，SFTP v3 的浏览子集由 Prisena 自己实现为有界编解码；不采用任何第三方 SFTP crate。**

理由：

1. **russh 满足 D6 的认证与信任规则，并且是纯 Rust**。libssh2 在这两项上同样满足，但它是 C 依赖，SFTP 层也不合格（见下一条）。三种 OpenSSH 新格式的加密私钥（Ed25519、ECDSA P-256、RSA-3072）加口令、以及密码，都只从内存传入并认证成功；错误或缺失口令在本地解码阶段失败，不会发给服务端【实测】。把 `HOME` 指向一套会改变行为的诱饵 `~/.ssh`、`SSH_AUTH_SOCK` 指向会计数的诱饵 socket 时，连接照常成功，agent 连接数为 0【实测】。host key 回调默认拒绝，能拿到 SHA-256 指纹，首次拒绝、固定后接受、轮换后拒绝都已实测。唯一的非纯 Rust 部分是 `ring`，它已经以 0.17.14 存在于 Host 依赖图中【实测，见第 6 节】。
2. **现有 SFTP 层都不满足“分配前限界、原始字节、请求与 handle 归属”的要求**：
   - russh-sftp 把文件名和 handle 都存成 `String`，并做有损 UTF-8 转换。实测中，非 UTF-8 文件名互相碰撞且无法再寻址；OpenSSH 第 129 个 handle 的字节被改写，导致 READDIR 与 CLOSE 失败、服务端 handle 泄漏【实测】。
   - openssh-sftp-client 按服务端声明的长度和条目数预留内存，实测出现 512 MiB 的单次分配和 192 GiB 的分配请求【实测】。
   - libssh2 对 READDIR 回复豁免 256 KiB 上限（实测 RSS 268 MiB）；超时后释放目录 handle 时以 100% CPU 卡住；畸形回复被当成目录结束【实测】。
3. **SFTP v3 的浏览子集很小，自有实现正好对应 Driver 契约**。浏览只需要 INIT/VERSION、OPENDIR、READDIR、CLOSE、LSTAT、REALPATH 六种请求（OPEN/READ 留给 WP12）。原型编解码约 1,250 行非测试代码（含注释），另有 12 个单元测试。它满足以下要求，原型均已实现并实测：
   - 回复按 request id 归属，handle 按本地 incarnation 管理；
   - READDIR 有界 read-ahead，并按请求顺序交付；
   - 先到的 EOF 不能早于更早的回复结束本轮遍历；
   - 取消按“收齐回复 → CLOSE → 等 STATUS”结算；
   - 发生成帧错误时毒化 channel，并按 channel 退役。

   同样 read-ahead 下，它与 russh-sftp 单遍 100 万项都约 3.4 s；串行时与 libssh2 都约 8.8 s（第 4 节）。
4. **采用 B 需要先处理 russh 的五个问题**（第 5 节）：
   - 客户端主动 CLOSE 后，服务端的确认不可见，会话内部条目泄漏；
   - 一个 channel 未消费时会阻塞整个连接；
   - 不强制接收窗口；
   - rekey 时不复查 host key；
   - RSA 用户私钥签名依赖受 RUSTSEC-2023-0071 影响的 `rsa` 预发布版。

   这些可以在 Driver 层规避或限定，也可以按仓库的 inventoried patch 流程修补，由 owner 选择（第 7 节）。

## 2. 候选与淘汰

| 候选 | 构成（本原型所用版本） | 结论 | 主要理由 |
| --- | --- | --- | --- |
| **B** | russh 0.65.0（`ring`、`rsa`）+ 自有 SFTP v3 编解码 | **推荐** | 见第 1 节 |
| A | russh 0.65.0 + russh-sftp 3.0.1（`RawSftpSession`） | 不推荐 SFTP 层 | 名字与 handle 有损转换（实测碰撞、无法寻址、handle 泄漏）；不解析扩展属性；出站队列无界；采用时还会改动根锁中 11 个已有包身份，而 B 只改 1 个（第 6 节） |
| E | russh 0.65.0 + openssh-sftp-client 0.15.10（引擎跑在 russh channel 流上，不启系统 ssh） | 淘汰 | 回复长度与条目数没有上限，按声明值预留（实测 512 MiB 单次分配、192 GiB 分配请求）；一次只有一个 READDIR 在途 |
| C | ssh2 0.9.6 + libssh2 1.11.1_DEV（vendored OpenSSL） | 淘汰 | READDIR 回复不受包长上限约束；超时后释放 handle 时 100% CPU 卡住；畸形回复被当成目录结束；Session 全局锁；C 依赖 |
| D | openssh 0.11.6（系统 `ssh` 进程 + ControlMaster）+ openssh-sftp-client | 淘汰 | 无法在不读 ambient 配置的前提下满足 D6，见下 |
| 其他 | async-ssh2-lite 0.5.0、async-ssh2-tokio 0.13.0、libssh-rs 0.3.8、thrussh 0.49.0、makiko 0.2.5、ssh-rs 0.5.0、wezterm-ssh 0.4.0 | 只做元数据筛选，未运行 | 前两个分别是 ssh2、russh + russh-sftp 的高层封装，继承其底层问题（async-ssh2-lite 最后发布于 2024-07；async-ssh2-tokio 在 crates.io 的 license 字段为 non-standard）；libssh-rs 是 libssh C 绑定，问题与 C 同类；thrussh 是 russh 的上游旧分支；makiko 为 Unlicense、采用度低；ssh-rs 与 wezterm-ssh 已一年以上未发布【宣称/元数据】 |

**D 的淘汰依据**【源码 + 实测】：
- openssh 0.11.6 的 `SessionBuilder` 用 `Command::new("ssh")` 从 PATH 启动系统 ssh，并固定 `BatchMode=yes`（`src/builder.rs:408-425`）。文档写明需要从 STDIN 交互的认证会失败（`:296`），所以密码和私钥口令都无法提供。
- 私钥只能是 `-i` 文件路径，与 vault 的内存凭证不兼容。
- 即使加上 `-F /dev/null`，本机 `ssh -G`（OpenSSH_10.3p1, LibreSSL 3.3.6）显示的生效默认值仍包括（[`results/system-ssh-defaults.txt`](../../spikes/storage-browser-sftp/results/system-ssh-defaults.txt)）：
  - `identityfile ~/.ssh/id_rsa … ~/.ssh/id_ed25519_sk`；
  - `userknownhostsfile ~/.ssh/known_hosts ~/.ssh/known_hosts2` 和 `globalknownhostsfile /etc/ssh/ssh_known_hosts …`；
  - `updatehostkeys true`，会写用户的 known_hosts；
  - 未关闭的 agent（`SSH_AUTH_SOCK`）。
- builder 只暴露 `-F`、`-i`、`StrictHostKeyChecking` 和 `UserKnownHostsFile`，不暴露 `GlobalKnownHostsFile`、`IdentityAgent`、`UpdateHostKeys`。
- 首次信任只能另起 ssh-keyscan 或用 `accept-new` 写文件，取得指纹与实际连接之间存在 TOCTOU。
- 此外，它依赖未固定版本、带 Apple 修改的系统 ssh，并保留常驻的 ControlMaster 进程和控制 socket。

## 3. 评估项结果

下表中的 B、A、E 共用同一个 russh 传输；它们的差别只在 SFTP 层。“满足 / 部分 / 不满足”是对 Driver 契约（完整设计第 6.4、7、10、11 节）而言。

| 评估项 | B russh + 自有编解码 | A russh + russh-sftp | E russh + openssh-sftp-client | C ssh2 / libssh2 | D openssh 进程 |
| --- | --- | --- | --- | --- | --- |
| 1 认证面 | 满足【实测】 | 同 B | 同 B | 满足【实测】 | 不满足【源码 + 实测】 |
| 2 host key 与算法 | 满足，rekey 不复查【实测 / 源码】 | 同 B | 同 B | 满足【实测】 | 部分 |
| 3 SFTP 控制粒度 | 满足【实测】 | 部分 | 部分 | 不满足 | 同 E |
| 4 有界输入 | 满足【实测】 | 部分（名字与 handle 有损） | 不满足【实测】 | 不满足【实测】 | 同 E |
| 5 取消与清理 | 满足，受 russh CLOSE 问题影响【实测】 | 部分【实测】 | 部分【源码】 | 不满足【实测】 | 不适用 |
| 6 浏览与读取分 channel | 满足，存在跨 channel 背压耦合【实测】 | 同 B | 同 B | 部分（全局锁）【实测】 | 未评估 |
| 7 OpenSSH 行为 | 服务端行为，与客户端无关【实测】 | 同左 | 同左 | 同左 | 同左 |
| 8 性能与归零 | 见第 4 节，均已实测 | 同左 | 同左 | 同左 | 未运行 |
| 9 依赖足迹 | Host 图 +71 包（锁 +71），纯 Rust + 已有 `ring` | Host 图 +77（锁 +73），改动 11 个已有身份 | Host 图 +88 | +3 包，但引入 libssh2 与 zlib 的 C 构建 | 依赖系统 ssh |

### 3.1 认证面

- **russh**【实测】：`decode_secret_key(text, Some(passphrase))` 能解开 `ssh-keygen` 生成的三种 OpenSSH 新格式加密私钥。
  - RSA 用户私钥用 rsa-sha2-* 签名：原型按 server-sig-algs 选择，取不到时回落到 rsa-sha2-512 而不是 SHA-1。OpenSSH 10.3 默认不接受 `ssh-rsa` 签名，所以认证成功本身也说明用的是 rsa-sha2-*【协商】。
  - 错误口令得到 `SshKey: cryptographic error`；缺少口令得到 `The key is encrypted`。两者都发生在本地，不产生认证请求。
  - 密码认证成功；错误密码被服务端拒绝。
- **russh 的 ambient 访问**【源码】：`std::fs`、`home_dir` 和 `SSH_AUTH_SOCK` 只出现在需要显式调用的辅助函数中：`keys::load_secret_key`、`keys::known_hosts::*`、`AgentClient::connect_env`。`client::connect_stream` 路径上不读文件，也不读环境变量；诱饵测试与此一致【实测】。
- **russh 的秘密处理**【源码】：
  - 有缺口：`decode_secret_key` 把 base64 拼进普通的 `String`（`src/keys/format/mod.rs:51`），不会被清零。
  - 已处理：密码在 `auth::Method::Password` 被 drop 时 zeroize（`src/auth.rs:307-313`）。
  - Driver 应该只持有 vault 交来的 zeroizing 值，并接受库内部会有短暂副本。
- **libssh2**【实测】：`userauth_pubkey_memory` 能处理同样三种加密私钥（需要 OpenSSL 后端）。错误口令的报错文案是“Unsupported private key file format”，具有误导性。libssh2 只在显式调用 agent 或 known_hosts API 时才使用它们，也不读 config【宣称】。诱饵测试中 agent 连接数同样为 0。

### 3.2 host key 与算法协商

- **russh**：
  - 调用时机【源码】：`Handler::check_server_key` 在 key exchange 签名验证之后、认证之前调用，默认实现返回拒绝（`src/client/mod.rs:2063-2078`）。
  - 指纹【实测】：回调中按公钥 blob 计算的 `SHA256:` 指纹，与 `ssh-keygen -lf` 输出一致。
  - 首次信任与变化检测【实测】：
    - 首次连接得到 `UnknownKey`，同时报告算法和指纹；
    - 指纹固定后接受；
    - 服务端换 key 并重载 sshd 后，旧指纹得到 `changedRefused`。
  - 算法限制：russh 的默认算法列表含 `ssh-rsa`（SHA-1）【源码 `src/negotiation.rs:230`】。对只提供 `HostKeyAlgorithms ssh-rsa` 的端点：
    - 默认配置会协商到 `ssh-rsa`【协商 / 实测】；
    - 原型的显式列表（`mlkem768x25519-sha256`/`curve25519-sha256`、`ssh-ed25519`/`ecdsa-sha2-*`/`rsa-sha2-512`/`rsa-sha2-256`、`chacha20-poly1305`/`aes-gcm`、`hmac-sha2-*-etm`、不压缩）得到 `NoCommonAlgo`【实测】。
    - 因此 Driver 必须显式设置 `Preferred`，不能依赖库默认值。
  - 缺口【源码】：rekey 时只验证签名，不调用回调，也不比较首次 host key（`src/client/mod.rs:2042-2078`）。能在已加密会话里发起 rekey 的只能是已经认证过的同一个对端，风险较低，但这与 OpenSSH 客户端的行为不同。
- **libssh2**【实测】：
  - `handshake()` 之后、认证之前，用 `host_key()` 取得 blob 并自行计算 SHA-256；
  - `method_pref` 能限制算法，弱端点握手失败；
  - 换 key 后旧指纹被拒绝。

### 3.3 SFTP 控制粒度

- **B**【实测 + 单元测试】：
  - 各操作都可以直接调用；
  - 回复按 request id 归属，未知 id 毒化 channel；
  - handle 按本地 incarnation 管理，CLOSE 之后旧 incarnation 在本地就被拒绝，不会发到复用了同一 handle 字节的新目录；
  - read-ahead 实测 1、4、16；
  - 对 EOF 先于更早 NAME 到达的服务端，仍然交付 3 项并记录 `eofArrivedBeforeEarlierReply=1`，没有提前完成（evilorder）。
- **A**：
  - 【源码】`RawSftpSession` 提供 opendir/readdir/close/lstat/realpath，request id 由内部原子计数分配，回复按 id 匹配，迟到的回复丢弃；
  - 【实测】没有内建 read-ahead，调用方用有序 future 集合可以做到 4、16 路；
  - 【源码 `src/client/session.rs:180-208`】高层 `SftpSession::read_dir` 把整个目录收集进内存，并且每来一批都重建一次向量，大目录不可用。
- **E**【源码】：`ReadDir` 流一次只发一个 READDIR；收到空的 NAME 就当作结束（`src/fs/dir.rs`）。
- **C**：
  - 【源码】`File::readdir` 每次返回一项，libssh2 内部一次只有一个 READDIR，调用方看不到 request id 和 handle；
  - 【实测】在 evilcount 中，libssh2 遇到空文件名返回 0，ssh2 把 0 映射为“no more files”，畸形回复因此被当成正常 EOF。

### 3.4 有界输入（在分配之前）

- **russh 传输层**：
  - 已限界【源码】：先读 packet_length，若超过 256 KiB 加余量就在分配之前拒绝（`src/cipher/mod.rs:313`）；SSH 标识行限制为 255 字节和 20 行前导（`src/ssh_read.rs:10-11`）。
  - 接收窗口不强制【源码】：超出窗口的数据只是不记账，照样交给 channel（`src/session.rs:316-320`），而且窗口在数据到达时就重新打开，与应用是否消费无关（`src/client/encrypted.rs:598-611`）。
  - 因此单个 channel 缓冲的上界来自 `channel_buffer_size`（默认 100 条消息）乘以单包大小，而不是来自窗口。
- **B**【单元测试 + 实测】：
  - 回复长度（256 KiB）、每个回复的名字数（1024，并检查 `count × 12` 不超过剩余字节）、名字长度（1024）、longname、handle（256，draft-02 上限）、状态文本、扩展数，都在使用前检查；
  - 名字始终是原始字节，非 UTF-8 名字可以原样 LSTAT；
  - evilbig：声明 512 MiB 时在 4 字节长度头就拒绝，最大单次 Rust 分配 64 KiB；
  - evilcount：声明 0xFFFFFFF0 个名字，被拒绝。
- **A**：
  - 已限界：
    - 【源码 `src/utils.rs:12-24`】包长不超过 `Config.max_packet_len`（默认 256 KiB），在 `vec![0; len]` 之前检查；
    - 【源码 + 实测】名字数经 serde 的 cautious 预分配限制，evilcount 的最大分配为 1 MiB。
  - 有损转换【源码 `src/buf.rs:19-23`、`src/protocol/handle.rs:5-8`、`src/protocol/file.rs`】：文件名与 handle 都按有损 UTF-8 转成 `String`。实测后果：
    - `\xff` 和 `\xfe` 都变成 U+FFFD，4 个名字只剩 3 个不同；三个非 UTF-8 名字回送 LSTAT 都得到 `NoSuchFile`；
    - OpenSSH 的 handle 是 4 字节槽位号，第 129、130 个 handle（`00 00 00 80`/`81`）被改写成 `00 00 00 EF BF BD`，READDIR 返回 `Failure`，两个 handle 无法关闭，服务端目录 fd 泄漏；
    - evilhandle：handle 字节为 `ff fe 80 00` 时同样失败。
  - 【源码 `src/protocol/file_attrs.rs:404`】`ATTR_EXTENDED` 被截掉而不解析，服务端一旦带扩展属性，同一回复里后续条目会错位。
  - 【源码 `src/client/mod.rs:100`】出站队列是 `unbounded_channel`。
- **E**：
  - 【源码】`read_in_one_packet` 先做 `len - 5`，未检查下溢，也不设最大值（openssh-sftp-client-lowlevel 0.7.3 `src/read_end.rs:198-203`），然后按声明长度一次性 `reserve`（tokio-io-utility 0.7.6 `src/async_read_utility/inner.rs:204`）。
  - 【实测】evilbig：最大单次分配 536,870,942 字节，RSS 266 MiB；evilcount：最大单次分配请求 206,158,429,440 字节。
- **C**：
  - 【源码 libssh2 `src/sftp.c:322-333`】SFTP 包限制为 256 KiB，但对 READDIR 的 NAME 回复豁免，随后按声明长度 `LIBSSH2_ALLOC`；
  - 【实测】evilbig 的 RSS 升到 268 MiB。C 分配不经过 Rust 分配器，所以记录的是 RSS。

### 3.5 取消与清理

- **B**【实测】：
  - 显式取消：在 100 万项目录中读到 5,000 项后取消，此时有 8 个 READDIR 在途。引擎停止发新请求，收齐 7 批共 700 项，然后 CLOSE 得到 OK，共 20.5 ms；服务端目录 fd 归零，channel 可以继续使用。
  - drop 列举 future：账面上还留着 8 个请求和 1 个 handle；`close_all_handles` 用 0.6 ms 收齐并关闭，服务端 fd 归零。之后迟到的回复按 id 停放，不会串到其他请求。只有发送中途被打断才会毒化 channel。
  - channel 退役：发 EOF 后，sftp-server 退出，0.6–0.8 ms 内收到服务端的 CLOSE。
  - 服务端被 SIGSTOP 时：2 s 超时，等 3 s 仍无 CLOSE，改为强制 CLOSE；同一连接上的兄弟 channel 的 LSTAT 和列举都正常。SIGCONT 后，被停的 sftp-server 退出。
- **russh 的 CLOSE 缺陷**：
  - 机制【源码】：客户端主动 CLOSE 时，russh 先删除协议层的 channel 记录（`src/session.rs:287-295`）；服务端回的 CLOSE 因而被判为“not established”，直接忽略（`src/client/encrypted.rs:529-531`）。结果是 `Channel::wait()` 既收不到 Close 也收不到 None，会话级的 sender 条目要到连接结束才释放。`into_stream()` 的流在 drop 时也会派生一个分离任务去发送 CLOSE（`src/channels/io/mod.rs:30-43`），所以 A 和 E 都受同样影响。
  - 实测：先 CLOSE 时，3 s 内看不到确认，而服务端的 sftp-server 早已退出。
  - 规避：先发 EOF 走服务端发起的关闭，就能正常确认【实测】。
- **A**【实测】：
  - drop 一个已经发出的 READDIR future 后，会话仍可用，但那一批已被服务端消费：下一个 READDIR 返回第二批，首批 100 项静默丢失；handle 也不会自动关闭。
  - 每个 SFTP 会话另有 2 个后台任务。
- **E**【源码】：底层读取不是 cancel-safe 的（库文档自述）；另有 flush 和 read 两个后台任务。
- **C**【实测】：
  - evilbig 中，读取在 20 s 会话超时后报错；随后 `Drop for File` 强制以阻塞方式调用 `libssh2_sftp_close_handle`（ssh2 `src/sftp.rs:799-815`），在半包状态下 70 s 看门狗内没有返回，CPU 100.7%。较早一次没有看门狗的运行中，该进程持续超过 10 分钟后被手动终止；那次的输出没有保存为结果文件。
  - 服务端只是被停止、没有发半包时，A channel 2 s 超时；同一 Session 上的 B channel LSTAT 正常；A 的 CLOSE 在又一次 2 s 超时后返回。
  - 所有调用串行化在 Session 的互斥锁上。

### 3.6 浏览与读取分用不同 channel

- **russh 系**【实测】：
  - 同一连接上，B channel 列举 10 万项（617 ms）与 R channel 顺序读 64 MiB（433 ms，16 个 32 KiB READ 在途）同时进行，服务端各有一个 sftp-server。
  - 耦合【实测】：R channel 发出 256 个 32 KiB READ 后不消费回复，B channel 的 REALPATH 被阻塞 3 s（`Deadline`）；R 排空（24 ms）后，B 的迟到回复被收齐，B 恢复正常。
  - 原因【源码】：每个 channel 的消息队列有界（`channel_buffer_size`），队列满时会话主循环停在 `chan.send().await`（`src/client/encrypted.rs:611`），整个连接停止读 socket。
  - 结论：分 channel 隔离了协议状态和清理，但不隔离背压。
- **libssh2**【实测 + 源码】：可以开多个 SFTP channel，但所有调用都经过 Session 的全局锁。

### 3.7 OpenSSH 10.3p1 的行为（服务端事实，与客户端库无关）

“不可搜索目录”一项用自有编解码、russh-sftp 和 libssh2 三个客户端分别复现；其余各项用自有编解码测得，因为它能看到原始字节和状态码。

- **跳项后照常 EOF**【实测，`behaviors-*.json`；源码 [sftp-server.c `process_readdir`](https://github.com/openssh/openssh-portable/blob/V_10_3_P1/sftp-server.c#L1121)】：
  - 对“可读但不可搜索”（`r--`）的目录，readdir(3) 列出 50 项，而 SFTP 第一个 READDIR 就是 EOF，0 项。
  - 对路径正好 4000 字节的目录，readdir(3) 有 6 项，SFTP 报告 5 项：
    - 200 字节名字 `B…B` 在服务端 `dir + "/" + name` 拼入 PATH_MAX 缓冲时被截断，随后 lstat 失败，静默跳过；
    - 实际为 0 字节的 `A…A-long-name-…` 被截断成同目录已有的 94 字节名字 `A…A`，并以后者的属性（7 字节）报告，这是服务端报告的错误属性。
  - 因此 EOF 只能作为 `ServerReported`（完整设计第 6.4 节，B21）。
- **NO_SUCH_FILE 的含混映射**【实测；源码 [`errno_to_portable`](https://github.com/openssh/openssh-portable/blob/V_10_3_P1/sftp-server.c#L213)】：对叶名字不存在（ENOENT）、父项是文件（ENOTDIR）、父项是符号链接环（ELOOP）分别做 LSTAT，都得到 `NO_SUCH_FILE`；父目录不可搜索（EACCES）得到 `PERMISSION_DENIED`（B22）。
- **其他**：
  - 每个 READDIR 最多返回 100 项；
  - `limits@openssh.com` 报告最大包 262,144、最大读 261,120、最大打开句柄 1,048,571【实测】；
  - handle 是 4 字节槽位号，CLOSE 后按后进先出复用（[`handle_new`](https://github.com/openssh/openssh-portable/blob/V_10_3_P1/sftp-server.c#L330)）【源码】，所以 handle incarnation 是必需的。

## 4. 测量数据与方法

**环境**：
- 客户端：Apple Silicon，macOS 27.0.1，Rust 1.98.1，release 构建。
- 服务端：Docker Desktop 29.3.1 中的 Alpine 3.24，index digest 已固定；OpenSSH 10.3p1，外部 sftp-server。
- 网络与存储：端口只绑定 `127.0.0.1`；`/data` 为 tmpfs，100 万个空文件约 2–3 s 生成。
- 文件名：形如 `part-0000123-04a7780b.parquet`，29 字节。
- 消费者：每个引擎都用同一个有界消费者，只保留 500 项窗口和全部原始名字的顺序无关哈希；各引擎得到的哈希完全一致，说明看到的集合相同。
- 进程：每次测量一个进程，`maxRSS` 取 `getrusage` 的峰值；Rust 分配由计数全局分配器记录。
- 结论适用范围：都是单次运行，用于同条件比较，不作为 BrowserPolicy（D8）的数值。

**单遍列举**（[`results/list-*.json`](../../spikes/storage-browser-sftp/results/)；时间为一遍列举本身；“首批”从 OPENDIR 发出算起）：

| 目录 | 引擎 | READDIR 在途 | 单遍时间 | 首批 | 峰值 RSS | Rust 峰值 / 最大单次分配 |
| --- | --- | --- | --- | --- | --- | --- |
| 10 万 | B 自有 | 1 / 4 / 16 | 0.99 / 0.37 / 0.36 s | 1.5–1.6 ms | 9.3–9.4 MiB | ≤0.4 / 0.1 MiB |
| 10 万 | A russh-sftp | 1 / 4 / 16 | 0.97 / 0.40 / 0.36 s | 1.4–1.9 ms | 9.4–9.8 MiB | ≤0.4 / 0.1 MiB |
| 10 万 | E openssh-sftp-client | 1 | 1.15 s | 2.6 ms | 9.4 MiB | 0.3 / <0.1 MiB |
| 10 万 | C libssh2 | 1 | 0.96 s | 3.4 ms | 11.0 MiB | （C 分配不计入） |
| 100 万 | B 自有 | 1 / 4 / 16 | 8.76 / 3.37 / 3.36 s | 1.3–1.5 ms | 9.2–9.7 MiB | ≤0.4 / 0.1 MiB |
| 100 万 | A russh-sftp | 1 / 4 / 16 | 8.32 / 3.36 / 3.34 s | 1.3–1.4 ms | 9.4–10.3 MiB | ≤0.6 / 0.1 MiB |
| 100 万 | E openssh-sftp-client | 1 | 9.49 s | 2.5 ms | 9.4 MiB | 0.3 / <0.1 MiB |
| 100 万 | C libssh2 | 1 | 8.78 s | 3.3 ms | 11.0 MiB | （C 分配不计入） |

**解读**：
- 100 万项约 10,002 次 READDIR，服务端返回 154 MB。串行时每轮约 0.85 ms；4 路在途后约 3.4 s，主要瓶颈变为服务端对每项做 lstat 和格式化 `ls -l`，16 路不再提速。
- 正常服务端下，四个引擎都能以流式、有界内存完成一遍；差别只出现在异常输入和清理路径（第 3.4–3.5 节）。
- 测量是本机回环（亚毫秒 RTT）的结果，没有测高 RTT。

**清理与归零**（[`results/cleanup.json`](../../spikes/storage-browser-sftp/results/cleanup.json)、`cancel.json`、`list-*.json`）：
- 服务端【实测】：每次断开后，sftp-server 进程数为 0，`/data` 下的打开 fd 为 0，sshd-session 进程从 2 回到 0；channel 退役后、断开前，sftp-server 已经为 0。
- 客户端【实测】：
  - 一个 russh 连接只有 1 个 tokio 任务（会话循环），断开后为 0；自有编解码不增加任务；russh-sftp 每个会话加 2 个；
  - OS 线程恒为 3（主线程 + 2 个 worker）；
  - 每个连接占 1 个 fd，断开后回到基线。

**敌意子系统**（`evil-*.json`；sshd 用 `ForceCommand` 把 `evil*` 账号接到脚本化的 SFTP 子系统，走真实的 sshd 和传输）：

| 输入 | B 自有 | A russh-sftp | E openssh-sftp-client | C libssh2 |
| --- | --- | --- | --- | --- |
| NAME 声明 512 MiB，并实际流出 256 MiB | 读到长度头即拒绝，最大分配 64 KiB | 拒绝，会话终止，32 KiB | 单次分配 512 MiB，RSS 266 MiB，20 s 后由调用方超时 | RSS 268 MiB；20 s 后超时，释放 handle 时卡住（100% CPU） |
| 声明 0xFFFFFFF0 个名字，实际仅 64 字节 | 拒绝（超过上限 1024） | 解码失败，会话终止，≤1 MiB | 分配请求 192 GiB，后台任务失败 | 当作正常 EOF，0 项，无错误 |
| handle 字节 `ff fe 80 00` | 2 项，正确 | `Failure`（handle 被改写） | 2 项，正确 | 2 项，正确 |
| EOF 先于更早的 NAME | 3 项，记录 EOF 越序 1 次，未提前完成 | 3 项（调用方按序处理） | 3 项（串行） | 3 项（串行） |

## 5. russh 本身需要处理的问题（采用 B 的前提）

| # | 问题 | 证据 | Driver 层规避 | 根治 |
| --- | --- | --- | --- | --- |
| R1 | 客户端主动 CLOSE 后，服务端的 CLOSE 被忽略：确认不可见，会话级 sender 条目泄漏到连接结束 | 【源码】`session.rs:287-295` 与 `client/encrypted.rs:529-531`；【实测】3 s 内无确认，而服务端已关闭 | 退役一律先发 EOF（实测可确认）；只对卡住的 channel 强制 CLOSE，把它记入 Quarantined；单个连接的强制关闭次数达到上限后，回收整个连接 | 补丁或上游修复：对已发出 CLOSE 的 channel 转发服务端 CLOSE 并移除条目 |
| R2 | 一个 channel 不消费会阻塞整个连接（背压耦合） | 【源码】`encrypted.rs:611`；【实测】兄弟 channel 阻塞 3 s | 每个 channel 持续读取并交给有界编解码，同时限制在途回复字节总量：在途请求 × 最大回复 ≤ `channel_buffer_size` × 单包上限。WP12 的读取最好用单独的连接 | 改为按 channel 独立背压，需改动 russh 的会话循环，代价较大 |
| R3 | 不强制接收窗口；窗口随数据到达重新打开，而不是随消费 | 【源码】`session.rs:316-320`、`encrypted.rs:598-611` | 由 R2 的预算与有界队列兜底，单连接缓冲上界约为 100 条消息 × 单包 | 补丁：超窗数据按协议错误处理；窗口随消费调整 |
| R4 | rekey 时不复查 host key | 【源码】`client/mod.rs:2042-2078` | 无法在库外检测；对端须已持有会话密钥，风险较低 | 补丁：rekey 时比较 host key blob |
| R5 | RSA 用户私钥签名使用 `rsa =0.10.0-rc.18`，受 RUSTSEC-2023-0071（Marvin 计时侧信道）影响，尚无修复版本 | 【宣称】[RUSTSEC-2023-0071](https://rustsec.org/advisories/RUSTSEC-2023-0071.html)：截至 2026-09-12，0.9.10 与 0.10.0-rc.18 仍受影响 | v1 只接受 Ed25519 和 ECDSA 用户私钥加密码，RSA 只用于 host key 验证（公钥运算，不在受影响路径） | 等上游修复 |
| R6 | 默认算法列表含 `ssh-rsa`（SHA-1）；默认特性会把 `aws-lc-rs` 和 `flate2` 带入 Host | 【源码】`negotiation.rs:230`；【实测】弱端点协商；第 6 节 | 固定显式 `Preferred`；`default-features = false` 并只开 `ring`、`rsa` | 无需修改 |
| R7 | 私钥解码的中间副本不清零 | 【源码】`keys/format/mod.rs:51` | 缩短持有时间；只在认证时解码 | 补丁或上游修复 |

R1–R3 会直接影响 B12（取消与隔离）和 Quarantined 计费，WP10a 必须在设计中写明采用哪种方式。R6 已在原型中处理。

## 6. 采用需要的依赖政策工作

**对根锁的影响**：在 main `469cac33` 的副本上模拟“把候选加入 `prisena-core`”，用 cargo 的最小更新解析，对比 `Cargo.lock` 与 `cargo tree -p prisena`（Host）。副本在 scratch 目录，仓库本身未改动。

| 方案 | 锁中新增包 | 改动的已有包身份 | Host 图新增 | 带 build script / C 的新增包 | 预发布版 |
| --- | --- | --- | --- | --- | --- |
| B russh（`ring`、`rsa`） | 71 | `ctutils 0.4.2 → 0.4.7` | 71 | `curve25519-dalek`（构建期检测）、`nix`；不新增 C 库 | `ssh-key 0.7.0-rc.11`、`rsa 0.10.0-rc.18`、`pkcs1 0.8.0-rc.4`（均被 russh 精确锁定） |
| B′ russh（只开 `ring`，不开 `rsa`） | 68 | 同上 | 68 | 同上 | `ssh-key 0.7.0-rc.11` |
| A = B + russh-sftp | 73 | 共 11 个：`ctutils` 之外还有 `log`、`thiserror`、`thiserror-impl`、`js-sys`、`web-sys` 与 wasm-bindgen 族 | 77 | 同 B | 同 B |
| E = B + openssh-sftp-client | 88 | 同 B | 88 | 同 B | 同 B |
| C ssh2（vendored OpenSSL） | 3（`ssh2`、`libssh2-sys`、`libz-sys`） | 无 | 3 | libssh2（C）、zlib（C）；OpenSSL 复用 SQLCipher 已有的静态 `openssl-src` | 无 |
| russh 默认特性 | 72 | 同 B | 74（比 B 多 `aws-lc-rs 1.18.2`、`aws-lc-sys 0.46.0`、`untrusted 0.7.1`） | 把 aws-lc（C）带进 Host | 同 B |

**补充事实**：
- **加密后端**：B 复用 Host 已有的 `ring 0.17.14`，Host 现在只用 ring。`aws-lc-rs` 只经 Iceberg 和 Delta 插件出现在 Worker 图中。
- **许可证**：新增包都是宽松许可：Apache-2.0、MIT、MIT OR Apache-2.0；BSD-3-Clause（`curve25519-dalek`、`ed25519-dalek`）；MIT OR Apache-2.0 OR BSD-1-Clause（`fiat-crypto`）。分发时要把它们写进 [THIRD_PARTY_NOTICES](../../THIRD_PARTY_NOTICES.md)，BSD-3-Clause 要求保留版权声明。
- **MSRV 与 tokio**：russh 声明 rust-version 1.89，低于应用 crate 的下限 1.95。原型锁解析到与根相同的 tokio 1.53.1。
- **维护**：russh 发布频繁且仍处于 0.x，按 semver 每次次版本号升级都视为不兼容：0.63.1 至 0.65.0 在 2026-08-23 至 10-25 之间发布了 6 个版本。0.65.0 在本原型时只发布了 4 天。russh-sftp 3.0.1 发布于 2026-09-28，openssh-sftp-client 0.15.10 于 2026-10-01，ssh2 0.9.6 于 2026-06-30，libssh2-sys 0.3.3 于 2026-09-05（附带 libssh2 1.11.1_DEV 开发快照）【宣称/元数据】。
- **已知公告**：用 2026-10-29 的 RustSec advisory-db 快照逐包核对原型锁【宣称】：
  - 当前版本仍受影响的只有 `rsa`（R5）；
  - russh-cryptovec 与 russh 过去的 RUSTSEC-2026-0153/0154（CryptoVec 与 agent 帧的无界分配）已在 0.60.3 修复，原型所用的 0.62.0/0.65.0 不受影响；
  - ssh2、libssh2-sys、russh-sftp、openssh-sftp-client 在库中没有公告。
  - 没有运行 `cargo audit`（本机未安装）。

**采用 B 的工作清单**：
1. 按执行计划第 5.2 节，一次只提交一个改动 `Cargo.lock` 的 PR。
   - 在 `prisena-core` 中加入 `russh = { version = "=<选定版本>", default-features = false, features = ["ring", "rsa"] }`；manifest、lock、许可证记录和 BUILD/依赖说明一并提交。
   - 新包都来自 crates.io 原始归档，若不打补丁，就不需要 `third_party` 下的 inventory。
2. 如果 owner 选择修补 R1、R3、R4 或 R7，则照 ORC、Avro、Delta 的先例：
   - 在 `third_party/russh` 放入完整的 inventoried snapshot，并附原始归档 SHA-256、全量源码清单和精确 patch；
   - 在根 `[patch.crates-io]` 中指向它；
   - 增加 `*-source:check` 脚本，以及 `checks/` 下锁定的对抗测试。
   - 仓库的 `rusqlite` fork 采用的是公开 fork 的固定 commit，也是一种可选做法。
3. 自有 SFTP 编解码属于 Prisena 代码，直接放在执行计划指定的 `crates/prisena-core/src/workspace_browser/driver/sftp/`，不需要 inventory。原型的 `src/mini/` 与单元测试可以作为起点，但要接 WP0 的 Driver trait、OperationSlice 和 DispatchTicket，补齐 Quarantined 计费，并把 `Limits` 交给 BrowserPolicy（D8）。
4. Host 依赖门禁 [`scripts/check-host-graph.sh`](../../scripts/check-host-graph.sh) 只限制引擎和 workspace 包，russh 不会触发它。如果把编解码拆成新的 workspace 叶子 crate，需要把它加入 `host_packages` 允许列表。
5. 采用时重跑本原型。执行 `./run.sh`，并把 russh 版本改为选定版本：协商、认证、R1–R3 的实测结论都和具体版本绑定。

## 7. 需要 owner 决定的点

1. **库选型（D6）**：B（推荐）、A（需要先给 russh-sftp 打改动面很大的补丁：名字和 handle 改为字节、解析扩展属性）、或其他。
2. **russh 版本**：0.65.0 是原型实测的版本，但只发布了 4 天；0.64.1 已发布 3 周以上。选定的版本必须重跑本原型的 harness。
3. **R1–R4、R7 的处理方式**：
   - 只在 Driver 层规避：EOF 优先退役，强制关闭次数达到上限后回收连接，按回复字节限制在途请求；
   - 以 inventoried patch 修补；
   - 或先向上游提交修复，等待合入。
4. **RSA 用户私钥（R5）**：v1 是否接受 RSA 用户私钥。推荐不接受，只用 Ed25519/ECDSA 和密码；RSA host key 仍可验证。
5. **预发布依赖**：是否接受由 russh 精确锁定的 `ssh-key`、`rsa`、`pkcs1` 的 rc 版本进入 Host 图。
6. **代码位置**：编解码放在 `prisena-core` 的私有模块（执行计划的默认），还是放进独立的叶子 crate，以便隔离依赖和单独测试。
7. **WP12 的读取连接**：读取是否与浏览分用连接，而不只是分用 channel（R2）。这会影响 Connection 的连接数预算。

## 8. 风险、未决问题与未运行项

**风险与未决问题**：
- **服务端覆盖面**：只测了 OpenSSH 10.3p1 一个服务端。ProFTPD mod_sftp、AWS Transfer、Windows OpenSSH 等的 handle 形状、排序、扩展属性和错误码，都要在 WP10a 或 WP10b 中按端点资格化。
- **NAME 中带扩展属性的服务端**：自有编解码按 draft-02 有界解析，只在单元测试里验证过，没有遇到真实服务端。
- **客户端 path containment**：`LSTAT`/`REALPATH` 预检无法替代服务端隔离（完整设计第 3 节），也没有在本原型中处理。
- **背压耦合（R2）**：会让读取流量拖慢浏览。如果 WP12 复用同一连接，需要在那时重新测量。
- **测量条件**：没有高 RTT 和 WAN 测量，Docker Desktop 回环只有亚毫秒。read-ahead 的收益和首屏时间在高 RTT 下会不同，D8 的数值需要另测。
- **本机 OpenSSH 版本**：本机 `ssh` 是 OpenSSH_10.3p1 + LibreSSL；D 被淘汰的结论不依赖具体版本。

**顺带发现**（与本选型无关，未评估影响，供协调者转交）：
- 根锁的 `ctutils 0.4.2` 落在 RUSTSEC-2026-0385 的受影响范围内（修复版本 ≥0.4.4）。采用 russh 时它会被提升到 0.4.7。
- 根锁的 `tokio 1.53.1` 落在 RUSTSEC-2026-0386（`AsyncFd` 构造器的 I/O safety，informational unsound）的受影响范围内（修复版本 ≥1.53.3）。

**因环境原因没有运行或只做了部分的评估项**：
- 高 RTT、丢包下的列举测量：只有本机回环。
- 非 OpenSSH 服务端：未测。
- 系统 ssh 进程方案（D）：没有实际连接容器。这是为了避免让本机 ssh 提交用户真实的 `~/.ssh` 私钥；只记录了 `ssh -G` 和 crate 源码。
- rekey 时更换 host key（R4）：标准 OpenSSH 无法构造，只有源码证据。
- RSA 用户私钥计时侧信道（R5）：只有公告证据，没有测量。
- `cargo audit` / `cargo deny`：本机未安装，改用 advisory-db 快照逐包核对；对 GitHub API 的额外查询被 403 拒绝。
- x86_64 macOS 构建与 Windows：未做。应用目前只面向 macOS；`check-host-graph.sh` 要求两种 macOS 目标都可解析，`ring` 与 russh 都支持，但没有实际构建。
- russh 的 R1–R3 在 0.64.x 和更新版本上的表现：只测了 0.65.0。
