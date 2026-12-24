# BurnCloud Console

默认站点使用 [Dioxus Web](web/README.md)。Rust HTTPS 服务同时提供客户站点与独立运营站点。模型目录、售价、账户、密钥、推理、用量和资金审批连接到 Router 与 PostgreSQL。界面代码在 `web/dioxus`，`next` 只提供契约。旧终端界面可以单独构建。

## 部署客户服务

在新的发行目录执行下列命令。使用 Rust 1.100.0、`wasm32-unknown-unknown` 目标和 `wasm-bindgen-cli 0.2.130`。页面检查需要 Python 3 和 lxml。首次构建需要访问锁文件中的依赖。

```bash
cargo build --locked --release --bin burncloud-console
cargo run --locked --bin burncloud-console-build -- .
(cd web/dioxus && python3 verify.py)
./target/release/burncloud-console < /run/secrets/console.json
```

1. 先在独立环境验证迁移和数据库恢复。用配套的 Router 执行 `relay-migrate <路由配置文件>`，再执行 `relay-server <路由配置文件>`。限制 Router 为本机访问。将 Console 的账本库、身份库与 Router 的相应数据库和 schema 对齐。Console 启动时还会执行自己的迁移。
2. 在 Router 端配置可用渠道、真实上游、模型目录与生效的 USD 售价。使用 `[upstream]` 的 `require_key_files = true` 和各渠道的 `key_file`。只让服务账户读取密钥文件。清理示例配置中的测试上游。管理令牌应与 Router 配置的 SHA-256 摘要相符。
3. 将下列占位值替换为部署环境的私有值。配置通过标准输入传入。新库首次启动创建 `admin`，之后启动会校验其口令。运营人员使用独立身份和不同口令。配置需要列出所有应继续保留的命名运营人员，移除人员会停用对应身份。两个测试入账开关保持关闭。
4. 配置 HTTPS 入口并启动 Console。发布时将二进制、完整的 `web/dioxus/dist` 目录和配置作为同一版本切换。服务在启动时载入页面，更新文件后需要重启。保留上一版制品并先验证数据库兼容性，再执行版本回退。

```json
{
  "customer_origin": "https://www.burncloud.com",
  "customer_port": 18443,
  "ops_port": 18444,
  "relay_port": 18080,
  "web_dist": "/srv/burncloud/release/web/dioxus/dist",
  "certificate": "/run/secrets/internal-cert.der",
  "private_key": "/run/secrets/internal-key.pk8",
  "database": "<wallet PostgreSQL URL>",
  "identity": "<identity PostgreSQL URL>",
  "admin_token": "<Router admin token>",
  "ops_password": "<owner password>",
  "operators": [
    {"username": "ops.finance", "password": "<independent password>", "profile": "finance"}
  ],
  "identity_v2": true,
  "direct_funding_for_tests": false,
  "allow_test_payment_credits": false
}
```

客户自助充值走 Stripe Checkout。密钥只从环境变量读取，不要写入配置文件、日志或仓库。未同时设置下列两项时，`POST /console/v1/payments` 返回 `stripe_unconfigured`，运营双人审批入账不受影响。

| 变量 | 用途 |
|---|---|
| `STRIPE_SECRET_KEY` | Stripe 密钥，`sk_live_…` 或 `sk_test_…` |
| `STRIPE_WEBHOOK_SECRET` | Webhook 签名密钥，`whsec_…` |

已登录客户提交 `{"amount":"10.50"}`（USD，最少 0.50，最多两位小数）到 `POST /console/v1/payments`，服务端创建 Checkout Session 并返回 `checkout_url`。支付完成后 Stripe 向客户站点 `POST /stripe/webhook` 投递事件。Console 校验 `Stripe-Signature`，按本地支付单核对账户、币种和金额，再以 `credit_id=stripe-<session id>` 调用 Router `POST /admin/v1/credits`。同一 Checkout Session 或同一事件重复投递不会二次入账。查询 `GET /console/v1/payments?id=<payment_id>` 可看该笔状态。

上线前在 Stripe 仪表板把 webhook 指到 `https://<customer-origin>/stripe/webhook`，订阅 `checkout.session.completed` 与 `checkout.session.async_payment_succeeded`，并把上述两个密钥配进 Console 进程环境。本仓库不改 Stripe 账户设置，也不部署。

### 入口与验收

- 两个服务都监听 `127.0.0.1`。示例中的端口和域名仅用于说明。证书为 DER，私钥为 PKCS#8 DER。客户反向代理应校验回源证书和名称，保留客户的 Host、Origin、路径和查询串。配置中使用小写 HTTPS 来源，省去默认端口 443 和结尾斜线。只代理客户端口。外部域名变化时也要调整静态发布器的 canonical 地址。
- 运营入口为 `https://localhost:18444/ops/`。运营人员从受控环境访问，例如使用同端口的私有隧道。证书需要覆盖 localhost。限制访问权限，禁止将运营端、数据库或 Router 管理端口映射到客户站点。
- 在入口限制登录、注册频率和并发数。禁止缓存会话、密钥、账本、运营页面及 API 回复。不要记录 Authorization、Cookie、请求正文和响应正文。对长响应保留足够的读取时间，关闭流式响应缓冲。Console 限制单连接处理时间为 120 秒。
- 对客户域名发起 `GET /readyz`，使用配置的 Host。服务每 30 秒检查一次依赖。页面未装载、样本超过 90 秒、数据库或 Router 不可用、没有已上架且具有生效售价的模型时，返回 503。就绪时仅返回 `{"ready":true}`。探针不会调用付费模型。
- 在目标环境用两个隔离客户账户验证注册、登录、发钥、跨账户拒绝、注销和撤销。先核对凭证，再分别由两人发起和复核入账。用获准的小额预算运行一次指定模型，对照请求号、上游用量、计价、冻结释放与账本。出现超时先查流水。核实价格、透支政策、账单和备份恢复后再放量。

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
