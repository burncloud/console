# D12 第一版仅接收协议

Linux Console 的客户 HTTPS 监听器提供以下 POST 操作。运营站和浏览器不能领票。前置条件是用户通过现有账户会话确认部署，受信库存核实设备公钥和任务归属，且设备在本机确认接收。接收不授予分享、执行商业任务或计费权限。匿名安装包不受此协议影响。

| 路径 | 代次 | 成功结果 |
|---|---|---|
| `/node/v1/resources/authorize` | 0 | 首次签发，`grant.previous=null` |
| `/node/v1/resources/status` | 已签发 | 返回该代状态，不返回票据 |
| `/node/v1/resources/renew` | 当前 | 只在自然到期后，返回旧代的 `previous_status` 与同一绑定的新代授权 |
| `/node/v1/resources/revoke` | 同一意图 | 终止整个意图，包括续期竞态中新签的代次。源端回收无法确认时返回 503，允许重复撤销 |
| `/node/v1/resources/activate` | 当前 | 设备签名确认三件已核验并暂存。仅一次返回 `publish=true`。禁止重放和激活后续期 |

## 请求

受信库存必须在 D05 部署确认前填写 `console_local_offers`。默认 `receive_approved=false`，普通部署不产生接收授权。受信库存完成审批后才可置为 true。以下信息进入部署确认指纹，不向浏览器披露。

- `receive_key` 是 Ed25519 原始 32 字节验证公钥。`assignment_epoch` 和 `deployment_generation` 为独立的正整数。同账户同设备的二元组按字典序递增。
- `seed_roots` 和 `seed_nodes` 按双包、模型顺序分别指定已批准的两个 Linux resident 私有根目录和固定节点标识。此适配器仅访问同一非特权用户的本机 control.sock，目录权限 0700、套接字权限 0600。两个进程均使用现有 Legacy4MiB 直接来源。目录、来源和公钥均不可由 HTTP 请求指定。
- `receive_seconds` 为 60 至 7200 的整数，默认 600。签发还受原部署有效期限制。剩余时间不足 72 秒时不再签发，长传必须预留足够的部署有效期。

原账户会话确认快照时，在同一事务内生成 `console_receive_assignments`。变更已确认的库存、停用账户、撤除审批或确认更高代部署都会永久终止旧授权。旧授权回收未确认前，同账户同设备不能领新授权。重新启用账户不会恢复旧任务。仅经受信设备通道交付任务和范围，禁止客户端登记自己的授权。

账户端仅可对自己的任务调用 revoke。使用现有同源客户会话、Origin 和 x-console-csrf，正文为只含 task 正整数的 JSON 对象，不附设备签名。成功返回 task 和 revoked=true。其他四个操作只接受设备签名。

设备端固定签发服务 HTTPS origin 和受信证书，禁止重定向、缓存、记录请求或响应正文。使用 `application/json`，正文上限 16 KiB。禁止查询串、Cookie、浏览器来源头和云 API Key。单个 `x-burncloud-device-signature` 是 Ed25519 对以下 UTF-8 前缀紧接原始正文的签名，使用无填充 base64url。action 取路径末段，origin 包含 https:// 和非默认端口，无末尾斜杠。两个换行均为单字节 LF。

```text
burncloud/node/v1/resources/{action}\n{origin}\n
```

正文仅含 `task, binding, resources, receive_only, generation, sent_ms, nonce`。task 为正整数。sent_ms 是 UTC 毫秒，服务器允许偏差 15 秒。nonce 是每次新生成的 32 字节小写十六进制请求随机数。验签后在独立 PostgreSQL 提交中消费 (task,nonce)，业务拒绝、回滚或实例重启均不会释放。重复 nonce 只能用于已终止意图的幂等撤销。receive_only 必须为 true。binding 为 {scope,challenge}，challenge 为进程内本次意图独有的 32 字节随机数，用小写十六进制，在续期时不变。拒绝未知字段和重复字段。

`H(x)` 取紧凑 UTF-8 JSON 的 SHA-256，键按字典序排列，结果编码为无填充 base64url。scope 包含下列七个字段。方括号内的变量取自受信的账户和部署记录。

- account = H(["account",account])，workload = H(["workload",account,task])。
- device = H(["device",account,device])，intent = H(["intent",account,intent])。
- assignment_epoch = epoch，deployment_generation = deployment。
- artifact_manifest = H(["burncloud/d12/v1",MODEL,FILES,resources])。MODEL 与 FILES 使用 [固定清单](../web/local_plan.rs) 的原值。FILES 每项是文件名、长度、无前缀摘要组成的数组。

resources 固定为同顺序三个对象。digest 在清单摘要前加 `sha256:`，bytes 取原长度，legacy_only 依次为 true、true、false。source_version 依次为字符串 `964751881`、`964737114` 和固定模型 revision。模型本地别名为 `burncloud-qwen3:4b-q4km`。禁止仅按别名授权。

## 状态与交接

成功响应含 nonce、server_time_ms、status。状态对象包含 binding、generation 和 status，取值为 active、naturally_expired、revoked。授权响应另含 grant，其字段为 binding、resources、receive_only、generation、previous、expires_at_ms、links。客户端在固定 TLS 通道中核实响应来源、nonce、精确绑定及清单，再用请求发出时的单调时间加剩余时长计算保守期限。最多 32 代，单代上限 7200 秒。控制面提前 5 秒结束接收窗口，给三项回收确认预留时间。缺少任一有效回收回执都不续期。分片表摘要必须与第一代一致，旧能力不能重复使用。

设备本地保守期限到达后立即停止传输，保留旧代观察通道。在 Node 的 15 秒等待上限内，先用新 nonce 轮询旧代的 status，收到已认证的 naturally_expired 后才调用 renew。若仍为 active，不能据此延长本地期限。收到新代时复核旧代状态，撤销优先。未通过签名、范围或代次检查的请求不能得到新授权。拒绝使用无效响应，禁止自动重试取票。

后台空闲时每 250 毫秒检查待回收项。撤销先写入不可恢复的终止状态，再向源端收回全部授权。源端不可达时仍拒绝续期和激活，回收记录 pending，至少一秒后重试。此时在源端确认或其本地超时前，不能保证旧 bearer 已失效。数据库只存授权标识、绑定与能力摘要、分片表摘要及审计事件。审计按 task、generation、action 记录首次时间和授权截止时间。

首次及换代的 links 只交给受保护的接收进程，勿写入 URL、日志、网页、数据库或诊断包。持续观察状态，换代时保留旧通道，按原清单重验缓存。状态丢失、撤销、错代或响应无法核实均终止。普通传输失败不触发续期。设备提交前还须持有有效状态并通过 Node 的同步本地检查。控制面不会写入设备文件，也不证明本地激活成功。

当前 Node 的 Provider 仍仅用于测试。启用前须完成独立设备登记、库存审批、签发服务信任配置、Node 生产适配和真实双来源验证。源端不可达时不得宣称已回收。未获知 grant ID 的未交付签发只能等待源端超时。该接口不承诺双故障域可用性。

## 部分签发和待验风险

取得 resident 返回的有效授权 ID 后，通过独立数据库连接先提交到 console_receive_orphans，按任务和实际来源区分。不会保存票据。签发事务持有任务授权行锁，签发与审计提交时同步删除这两批暂存记录。失败时立即尝试撤销。后台检查遗漏的批次，跳过仍在签发的任务，确认回收后才清除。存在未回收批次时阻止相同账户、设备再次领取。

以下情况仍待独立验证，不能据此放宽授权。

- 正常续期依赖提前 5 秒回收来源授权。错过回执窗口时终止。
- 升级前须验证从 #83 存量记录回填各设备最高代次。尚未验证回填前不启用旧数据。
- 恢复撤销前的备份仍需外部防回滚校验，不能直接恢复签发。
- 取号后、独立提交前发生崩溃，数据库不可写或来源未返回 ID 时，两套系统无法原子提交。来源离线时已发 bearer 在回收成功或源端租期结束前仍可能被接受。不能把数据库终止时间当作源端回收时间。
