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

受信库存为已确认的 task 登记一条 `console_receive_assignments`。设备验证公钥为 Ed25519 原始 32 字节。epoch 与 deployment 为独立正整数。roots 和 nodes 按双包、模型的顺序分别指定已批准的 Linux resident 私有根目录及固定节点标识。审批默认关闭。设备公钥、来源及分配变更须撤销旧任务并重新确认。仅经受信设备通道交付任务和范围，禁止客户端登记自己的授权。

固定签发服务 HTTPS origin 和受信证书，禁止重定向、缓存、记录请求或响应正文。使用 `application/json`，正文上限 16 KiB。禁止查询串、Cookie、浏览器来源头和云 API Key。单个 `x-burncloud-device-signature` 是 Ed25519 对以下 UTF-8 前缀紧接原始正文的签名，使用无填充 base64url。action 取路径末段，origin 包含 https:// 和非默认端口，无末尾斜杠。两个换行均为单字节 LF。

```text
burncloud/node/v1/resources/{action}\n{origin}\n
```

正文仅含 `task, binding, resources, receive_only, generation, sent_ms, nonce`。task 为正整数。sent_ms 是 UTC 毫秒，服务器允许偏差 15 秒。nonce 是每次新生成的 32 字节小写十六进制请求随机数。receive_only 必须为 true。binding 为 {scope,challenge}，challenge 为进程内本次意图独有的 32 字节随机数，用小写十六进制，在续期时不变。拒绝未知字段和重复字段。

`H(x)` 取紧凑 UTF-8 JSON 的 SHA-256，键按字典序排列，结果编码为无填充 base64url。scope 包含下列七个字段。方括号内的变量取自受信的账户和部署记录。

- account = H(["account",account])，workload = H(["workload",account,task])。
- device = H(["device",account,device])，intent = H(["intent",account,intent])。
- assignment_epoch = epoch，deployment_generation = deployment。
- artifact_manifest = H(["burncloud/d12/v1",MODEL,FILES,resources])。MODEL 与 FILES 使用 [固定清单](../web/local_plan.rs) 的原值。FILES 每项是文件名、长度、无前缀摘要组成的数组。

resources 固定为同顺序三个对象。digest 在清单摘要前加 `sha256:`，bytes 取原长度，legacy_only 依次为 true、true、false。source_version 依次为字符串 `964751881`、`964737114` 和固定模型 revision。模型本地别名为 `burncloud-qwen3:4b-q4km`。禁止仅按别名授权。

## 状态与交接

成功响应含 nonce、server_time_ms、status。状态对象包含 binding、generation 和 status，取值为 active、naturally_expired、revoked。授权响应另含 grant，其字段为 binding、resources、receive_only、generation、previous、expires_at_ms、links。客户端在固定 TLS 通道中核实响应来源、nonce、精确绑定及清单，再用请求发出时的单调时间加剩余时长计算保守期限。最多 32 代，单代上限 7200 秒。当前源端最长 600 秒，提前 5 秒结束接收窗口，给三项回收确认预留时间。缺少任一回执都不续期。

首次及换代的 links 只交给受保护的接收进程，勿写入 URL、日志、网页、数据库或诊断包。持续观察状态，换代时保留旧通道，按原清单重验缓存。状态丢失、撤销、错代或响应无法核实均终止。普通传输失败不触发续期。设备提交前还须持有有效状态并通过 Node 的同步本地检查。控制面不会写入设备文件，也不证明本地激活成功。

当前 Node 的 Provider 仍仅用于测试。启用前须完成独立设备登记、库存审批、签发服务信任配置、Node 生产适配和真实双来源验证。源端不可达时不得宣称已回收。未获知 grant ID 的未交付签发只能等待源端超时。该接口不承诺双故障域可用性。
