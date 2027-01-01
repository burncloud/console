# T10 海外推理回执离线核验

在 Console 根目录运行 `cargo run --locked --offline --example v1_endurance < run.json`，或用 `cargo test --locked --offline --example v1_endurance` 验证合成样本。工具不发请求、不写账、不批准上线。只接受单个 UTF-8 JSON 对象，最大 16 MiB，字段名和类型见同名 Rust 文件及 `synthetic()` 算例。禁止放入密钥、原始问答或客户身份信息。

## 输入字段

- `source` 在批次和每条样本中必须完全相同。固定 `origin=https://www.burncloud.com/v1`、`provider=burncloud_gpu`、`overseas_client=true`、`currency=USD`。填写批次号、目标地区、独立客户端、网关与节点版本、节点号、物理 GPU、模型、权重与预先锁定的测试方案 SHA-256、价格版本和脱敏账户号。标识限 1–160 个 ASCII 字母、数字或 `_.:-`。
- `evidence` 指向受控证据索引。合成数据必须标记 `synthetic=true`。时间戳为 Unix 毫秒。`locked_ms` 早于实测起点，`start_ms` 到 `end_ms` 正好 24 小时。事先锁定 `timeout_ms` 至少 30000，完整响应与首个非空增量的 P95 上限 `limit_ms` 和 `first_limit_ms` 分别不超过 30000 和 5000。
- 采用单卡并发 1、热模型、关闭思考、约 512 输入、最多 64 输出的试点。专用钱包期间无其他收支，无期初期末冻结。`opening`、`closing` 及账单金额均为整数纳美元。`input_rate`、`output_rate` 为每百万 Token 的整数纳美元单价。仅接受可精确复算到纳美元的成交金额。人工修库、隔离错误、重复付款计数均须为零。
- `samples` 包含 `json`、`sse` 各 500 项，每组 `slot` 从 1 到 500。每小时每组都有记录。请求号、尝试号、追踪号、已执行的 GPU 回执号、账单证据号各自唯一。客户端耗时包括排队。普通请求 `first_ms=null`、`done=false`。正常流记录首个非空增量耗时，收到 [DONE] 才标记 `done=true`。`bill` 同时提供客户端用量和可信服务端计数，逐项对照。
- 正常成功记录 `fault=null`。真实失败必须保留，填 `reason`、`alert`、`acknowledged_ms`，本核验要求五分钟内收到告警、零实扣、全解冻。故障注入单独存档，禁止混入正常组。请为未执行的失败附上追踪和零扣费证据索引。

## 判定

每组至少 495 次成功，P95 取升序第 475 项。失败耗时按超时或更差值纳入。输出两组成功率（基点）、小时样本数、最大值、P95 和失败清单。漏样、证据冲突或格式错误会中止。只有标记现场且数值通过时退出码为 0。工具无法独立证明回执真伪、实际机房或 GPU 执行情况，复核人须核对原始证据、锁定方案和授权。
