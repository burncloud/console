# 第一版资源授权入口与断言

以下均为客户 HTTPS 入口。路径前缀为 `POST /node/v1/resources/`。控制面用例位于 [authority/tests.rs](../../src/customer/deploy/authority/tests.rs)。

| 入口 | 用例 | 关键断言 |
|---|---|---|
| authorize | device_scope_three_resource_renewal_and_terminal_revoke | 错密钥、错身份、错版本或重排不发放。重复领取失败。旧分配回收前不能领取新授权 |
| status | wall_clock_expiry_hands_off_without_a_connected_receiver | 离线到期后来源授权归零，旧代可查询，返回自然到期 |
| renew | 两个用例 | 到期后仅一次成功，前代连续，变更分片表、重启丢失或第 33 代均拒绝 |
| revoke | device_scope_three_resource_renewal_and_terminal_revoke | 跨账户、缺 CSRF 拒绝。来源离线时不报告回收成功，重试后授权归零，停用再启用也不恢复 |
| activate | device_scope_three_resource_renewal_and_terminal_revoke | 过期、丢失来源状态或撤销后不能发布。不同 ID 并发只能成功一次。相同 ID 重试返回同一决策 |

### 独立审查回归

- [并发控制](../../src/customer/deploy/authority/tests/races.rs) 覆盖状态跨期、续期与撤销抢锁、后台回收与新任务签发并发。
- [设备和激活](../../src/customer/deploy/authority/tests/receipts.rs) 覆盖未登记、错误来源、缺本机同意、缺任一资源、重复决策、跨实例重试、到期及撤销。
- [设备签名和来源](../../src/customer/deploy/authority/tests.rs) 重发被拒的原始续期正文与签名，换数据库连接池仍拒绝。部分签发后模拟撤销失败，核实回收队列、后台重试和新授权互斥。
