# D12 控制面验证

此处只记录第一版资源授权。参见[接口和上线前提](../node-resource-authority.md)及[用例表](features.md)。

## 从空库验证

使用 Linux 普通用户、仓库锁定的 Rust 依赖和本机 PostgreSQL 服务端工具。确保 initdb、pg_ctl、pg_dump 和 pg_restore 在 PATH 中。不要把生产连接或部署配置带入测试。先核对当前提交、工作树及工作流对应的 head。

```sh
git rev-parse HEAD
git status --short
cargo fmt --all -- --check
env -u DATABASE_URL cargo test --locked --workspace --all-targets --all-features
env -u DATABASE_URL cargo test --locked --workspace --all-features --doc
```

另在相同提交运行共享 CI 的 scripts/run-clippy.sh。测试使用独立 PostgreSQL 集群，各场景从空 schema 运行真实迁移。测试夹具随最后一个使用者退出回收临时集群。不得用数据库不可用时直接返回的方式通过测试。

设备请求经过实际 HTTP 处理函数、设备验签、数据库事务及 resident 控制报文。首个成功授权必须完整返回三项资源，来源侧必须存在三个相应授权。计时用例使用 60 秒模拟来源租期和 55 秒接收窗口，接收端不轮询时由后台回收，并通过旧状态、换代和撤销结果验证。其余边界用受控数据库时间值覆盖。

归档工作流链接、head、稳定 patch-id、测试汇总和用例结果。禁止保存请求、签名、票据或原始响应。没有成功完成授权、换代、撤销、拒绝复用和单次发布断言的记录，不能据此判定通过。

## 未验证

合成来源使用进程内 UnixStream 对。没有接入生产签发、真实常驻源、真实 TLS 监听器、设备登记通道或 Node 的生产接收进程。二进制端到端冒烟和现场验收仍待单独授权和受信配置。以后须以冻结客户端实测双站不可达时的三资源交付、续传重验、吊销、重启拒绝及最终本地发布，证据只保留脱敏结果。
