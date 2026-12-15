# BurnCloud Console

这个版本提供客户与运营 HTTPS API，保留原有的 Rust 页面状态、键位、金额与时区库。客户前端仅采用 Ratzilla。源码、键盘操作与独立构建步骤见 web/README.md。未提供经浏览器验收的 WASM 成品。

## 配合完整交付包使用

以下命令在配套交付包根目录执行。源码构建需要与本仓库锁文件匹配的离线归档和固定版本的 Next。旧交付包中的独立终端和网页清单已合并，不能只替换其中的 Console 目录。完整接口定义见交付包的 `docs/console-api.json`。

| 用途 | 从源码构建后运行 | 使用预编译程序 |
|---|---|---|
| 客户与运营 API、权限、客户驱动验收 | `./burncloud console-api-test` | `./console test` |
| 上述验收加异常单恢复 | `./burncloud console-test` | `./console test && ./console holds` |
| 前台启动本地 HTTPS 服务 | `./burncloud console` | `./console start` |
| 交互终端与自动验收 | `./burncloud tui`、`./burncloud tui-test` | `./console tui`、`./console tui-test` |
| 浏览器演示 | `./burncloud console-web` 构建并启动 | `./console web` 加载已有的网页资源 |

启动器只使用临时账户、回环测试上游和独立 PostgreSQL。客户前缀为 `/console/v1`，运营前缀为 `/ops/v1`。两者的主机名、端口、Cookie 名称和角色不同。启动器会打印监听地址、临时证书路径、运营口令文件路径及终端连接命令。不要将密码或服务凭证写进参数或日志。正常退出会删除临时数据库。

默认启动器为 admin 和 ops.finance 生成不同的本地测试口令。资金操作须通过 /approvals/request 申请，再由另一名有权限的用户确认或驳回。结果为 uncertain 时，先核对原记录，再通过 /approvals/recover 按原编号恢复。旧直接写入口仅供独立的单管理员回归测试使用。

## 源码

- `src/lib.rs` 保留纯 Rust 客户端状态与显示逻辑。原生依赖仅针对非 WASM 平台。
- `src/main.rs` 从标准输入读取一次本地私有配置，启动两套回环 HTTPS 服务。
- `src/entry.rs` 校验来源、CSRF、会话与请求大小，记录写操作和结果。未确认的写操作需与业务记录核对。
- `src/session.rs` 管理账户、密码、限流和会话。Router 持有写账本租约。注册中断后，同名用户可登录恢复开户。
- `src/customer.rs` 按会话账户查询资金、已入账费用、Token 明细和售价，管理密钥与路由偏好。
- `src/access.rs` 按配置初始化命名运营身份，保存角色与版本。角色变更使已有会话失效。
- `src/ops/approval.rs` 持久化双人审批，在 recovery 模块核对原始凭据、金额、冻结和借贷分录。
- `src/ops.rs` 处理客户、现有模型供给、审核、充值、限额、异常订单、服务状态及运营统计。
- `src/bridge.rs` 只允许固定的 Router 管理接口。浏览器不接收管理凭证。

## 独立测试

在仓库根目录使用 Rust 1.100.0。首次构建需获取锁文件中的依赖，包括固定提交的 BurnCloud Next 0.11。服务器、终端、报表、浏览器和示例共用根目录的 Cargo.toml 与 Cargo.lock。

```bash
cargo test --locked --workspace --all-targets --all-features
cargo test --locked --workspace --all-features --doc
cargo build --locked --all-features --bins --examples
```

数据库测试会创建表或测试 schema。不得连接生产库。Unix 环境默认使用本地 PostgreSQL 工具 initdb 和 pg_ctl。请使用普通用户运行测试。测试只在回环地址的临时端口监听，使用随机口令并在用完后停止和清理。也可通过 DATABASE_URL 指定独立测试库。其他平台须指定独立测试库。

报表程序 `burncloud-reports` 需要 `reports` 功能。终端程序 `burncloud-tui` 依赖 Unix 信号与 `stty`，需要交互式终端。浏览器构建与验收步骤见 [web/README.md](web/README.md)。完整交付包中的启动脚本、接口文档和跨服务验收工具需要单独提供。

## 可选的 v2 客户接口

从本版源码构建后，可在标准输入配置中设置 `"identity_v2": true`，启用带操作号的注册、签发和回执查询。默认关闭。v1 密钥签发仍只接受空对象。启用前请核实身份库写入权限。接口约定、丢失响应处理和双进程复验见交付包 `docs/console-identity-v2.md`。
