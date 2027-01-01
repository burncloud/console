# BurnCloud Web

## 默认客户站点

`web/dioxus` 使用 Dioxus 0.6.3。原生程序用 Dioxus SSR 生成静态页面。首页地球由 `src/globe` 在生成页面时写成 SVG，首次绘制即可显示。`world/preferences.js` 处理首次打开时的地区、外观和旧链接。发布时用站点脚本替换 `start.js`，负责目录、登录会话和控制台请求。界面只使用 Dioxus。字体、品牌和地图资源均随站点提供。

界面位于 Console 的 `web/`，服务端边界位于 `src/`。`next` 保持现有契约和装配职责。`web/core` 提供现有客户协议，`web/src/network.rs` 是两个构建入口共享的同源传输。运营入口仍由原来的独立主机提供。

### 构建

在仓库根目录使用 Rust 1.100.0。首次构建需要下载根包和 `web/dioxus` 各自锁定的依赖。构建前移走相应的旧产物目录。构建失败时不会发布半成品。

```bash
cargo run --locked --bin burncloud-console-build -- .
cargo run --locked --bin burncloud-console-build -- --preview .
```

| 构建 | 输出 | 账户行为 |
| --- | --- | --- |
| 默认或 `--web .` | `web/dioxus/dist/` | 使用同源客户 API，按服务端能力选择 v1 或 v2。运营端使用独立主机 |
| `--preview .` | `web/dioxus/preview-dist/` | 本机演示账户、演示验证码和示例费用，无邮件发送或真实账户操作 |

### 联机模式

按[客户服务部署说明](../README.md)启动 Rust 服务并指定 `web_dist`。客户和运营入口使用不同主机、权限和 Cookie。服务会识别正式版标记并区分页面，避免直接发布整个目录时的入口混用。预览构建只适用于本机展示。

| 页面 | 服务器行为 |
| --- | --- |
| 首页、模型广场、估价 | 读取 `GET /console/v1/catalog` 的已上架模型和当前售价。不同报价按整条渠道计算区间。无数据时显示空状态 |
| 注册与登录 | `GET /console/v1/features` 返回登录标记和 v2 能力。密码只发送给同源的认证接口。v2 注册在同一页面复用原操作号 |
| 控制台与用量 | 读取余额、冻结、分录和计量。按本地固定 UTC 偏移选今日、近 7 天或近 30 天。CSV 导出当前页，时间为 UTC 毫秒，金额为十进制美元 |
| 密钥 | 签发时只显示一次明文。密钥列表仅显示元数据。v2 丢失响应后先在当前页面查询原回执，再按编号撤销无法取回的密钥。停用和撤销只能针对有效密钥 |
| 试用与路由偏好 | 直接使用账户的默认通道。只有在账户设置中确认后才更改路由偏好。选择模型、输入自己的 API 密钥并确认计费后，向 `POST /console/v1/play` 提交一次请求。密钥输入随提交清空。超时先查用量与冻结 |
| 开发者文档 | 基址、复制按钮、cURL、Python 和 Node.js 示例共用当前站点的 API 地址。应用可用客户密钥直接调用 `GET /v1/models` 和 `POST /v1/chat/completions`。文档中的 JSON 回复是格式示例 |
| 运营后台 | 独立的 `/ops/` 入口使用 `/ops/v1/`。支持客户登录权限、限额、上架、候选价格、异常冻结、双人资金审批、授权、审计、统计、健康和报表。提交人不能审批自身申请 |

后台账号由部署配置管理。停用客户登录和停用 API 密钥是两项独立操作。资金入账需要先核验外部收款凭据，接口本身不收取银行卡款项。渠道密钥和 Router 管理令牌始终保留在服务端。

### 第一版下载和确认

英文下载页为 `/node/`，简体中文为 `/zh-cn/node/`。其他语言保留本地导航，安装说明回退到英文。下载页和安装指南不向模型目录发请求。复制链接只带站点地址和语言路径。

`web/node_release.rs` 的 `release()` 默认解析 `null`。经独立核验发布者签名后，才把记录替换为包含 `version`、`bytes`、`sha256`、`publisher` 的 JSON 对象字符串，重新构建站点和服务。安装包须置于客户站点产物的 `downloads/node/BurnCloud-Node-Setup-版本.exe`。服务启动时验证路径、长度、文件头和摘要。Windows 信任链仍须在发行环节独立验证。没有已审核安装包时页面明示暂不可下载。

浏览器只能申请清单内的本机部署。受信任的库存服务负责生成默认撤销的 `console_local_offers` 记录。服务按当前账户读取，复核绑定、快照、磁盘和过期时间。取消不提交。确认生成唯一任务号，任务保存在 `console_local_tasks`，不代表设备已经接收或完成。网页不传入命令或任意下载地址，不开启分享或收费接单。

### 模型和账单

自建模型需同时配置 Router 的模型授权与客户授权。公开目录显示有有效绑定的自建报价和处理地区。登录后只返回当前客户获准的自建报价。模型广场、详情、价格、试用和 API 示例沿用相同的模型 ID。指定的模型不可用时不会改选其他模型。用量页可按请求号查计量和相应的历史扣费，查询范围始终限定在当前账户。

### API 地址

- 线上默认地址为 `https://www.burncloud.com/v1`。自部署时将 Rust 服务的 `customer_origin` 设为客户访问的 HTTPS 源，例如 `https://gateway.example.org:9443`。重启服务后，文档首屏、规范网址和站点地图使用该地址，无需重建前端。
- 本地预览和无网页来源的本地客户端默认使用 `http://localhost/v1`。用浏览器打开本机服务时保留实际协议、回环地址和端口，例如 `https://127.0.0.1:18443/v1`。
- 页面只从浏览器当前来源生成示例，不接受链接参数指定 API 主机或策略。账户与密钥操作仍请求同源的 `/console/v1/`。单独发布静态文件不会自动提供推理接口。

### 地区、主题与路由

首次从外部进入 `/` 时，优先使用已保存的手动选择，再按浏览器语言顺序匹配。无匹配语言时使用浏览器时区，最终回退至英文。选择“跟随设备语言”清除语言偏好。明确的语言 URL 和站内跳转保留原页面。语言选择不读取定位权限或查询 IP，地球线路不改变请求路由。

英语使用 `/`，注册为 `/register/`。简体中文和繁體中文使用 `/zh-cn/`、`/zh-tw/`，分别提供独立的注册路径。`src/regions.json` 按选择器顺序定义全部 18 种语言、坐标和文字方向所需语言代码。语言菜单仅列出语言名称，城市只用于地球动画及其辅助说明。阿拉伯语与波斯语使用 RTL。每种语言有 23 个公开页面和 8 个禁止索引的账户页面。兼容 `/zh/`、`/docs/start/` 和旧式 `?lang=zh#/docs/models` 链接。

普通网址打开现代版，保留明暗偏好。在页面地址后加 `?theme=amber` 可打开琥珀色终端。已有参数时追加 `&theme=amber`，例如 `/zh-cn/docs/chat/?model=deepseek-v4-pro&theme=amber`。站内导航和语言切换保留主题。绿色屏幕只在当前页面生效。移除主题参数或在首页终端输入 `modern` 即可返回现代版。

### 验证

```bash
cargo fmt --all --check
cargo clippy --locked --all-features --all-targets -- -D warnings -D clippy::pedantic
cargo test --locked --all-features
cargo check --locked --lib --target wasm32-unknown-unknown
cd web/dioxus
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings -D clippy::pedantic
cargo clippy --locked --target wasm32-unknown-unknown -- -D warnings -D clippy::pedantic
cargo test --locked
cargo test --locked --features preview
node --test preferences.test.cjs
```

仓库数据库测试使用隔离的 PostgreSQL。两种站点构建完成前，Rust 生成器逐页回读规范链接、备用语言、索引策略、下载状态和站点地图。旧版 verify.py 仍使用早期页面数和链接白名单，无法验证新增页面。Node 仅用于测试浏览器偏好匹配。

---

## 兼容入口与运营后台

旧版桌面浏览器界面只使用 Ratzilla 0.3.0 的 DomBackend。初始语言跟随浏览器。账户、账单、密钥、模型售价和路由偏好均通过同源 /console/v1 请求。客户界面没有运营凭证。无外部脚本、字体或遥测。

### 构建

在本仓库根目录执行以下命令。工具链为 Rust 1.100.0、wasm32-unknown-unknown 标准库和 wasm-bindgen CLI 0.2.130。浏览器与原生目标共用仓库根目录的 `Cargo.lock`。独立仓库首次离线构建前，须先联网执行 `cargo fetch --locked`，或准备包含 Git 依赖的离线源。

```bash
cargo test --locked --lib client::
cargo test --locked --lib flow::
cargo test --locked --bin burncloud-console-build
cargo check --locked --lib --target wasm32-unknown-unknown
cargo run --locked --bin burncloud-console-build -- --console .
```

构建器运行 Cargo 和 wasm-bindgen，生成 web/dist 下的五个本地文件。只有模块构建和绑定均成功后才会发布该目录。若目标目录已存在，请先将旧版本移出。在配套交付包根目录执行 `./console web` 可使用原有预编译服务加载上述资源。若同时需要构建服务与网页，请在生成 `web/dist` 之前改用 `./burncloud console-web`。此命令要求选定的 Rust 工具链已安装 WASM 标准库，且 PATH 中的 wasm-bindgen 版本匹配。启动后使用终端打印的客户 HTTPS 地址及证书。客户入口为 /console/，运营入口为另一独立 HTTPS 主机上的 /ops/。两者均不能通过 file 协议打开。请只用本地临时账号，按 Ctrl+C 停止。测试中的数据库、证书和口令均为临时数据。

### 桌面操作

| 位置 | 操作 |
|---|---|
| 登录页 | F2 切换注册与登录，Tab 切换字段，Enter 提交。支持粘贴可打印 ASCII。F4 切换语言 |
| 通用 | 1 余额与用量，2 密钥，3 模型与价格，4 路由偏好，L 切换语言，? 帮助，Esc 取消，r 刷新，q 退出 |
| 明细与列表 | 上下键或 j、k 移动。Home、End 跳到页首尾。PgUp、PgDn 先移动一屏，到页边界时再请求相邻页 |
| 费用 | d 切换今日、近七日和近三十日。Enter 展开分录的九位小数金额、模型与三类用量。使用浏览器当前 UTC 偏移，跨夏令时的历史日期可能有一小时偏差 |
| API key | n 创建，Enter 确认，c 复制完整值，Enter 确认已保存。密钥只显示一次，60 秒后或切到其他标签页时隐藏。b 禁用或 x 吊销需输入 8 位前缀后按 Enter |
| 模型与价格 | 每项对应已上架且具有合规售价的模型和渠道。用上下键选择，查看每百万 Token 的输入、缓存输入、输出单价与生效时间。缓存回退时按普通输入计费。价格为九位小数 USD。长标识在列表中截断显示 |
| 路由偏好 | 选择价格、稳定或质量优先，Enter 查看修改内容，第二次 Enter 才提交。Esc 取消。响应不确定时按 r 查询服务端，禁止自动重试写入 |

余额及明细使用整数纳美元。摘要展示六位小数并向零截断。小于百万分之一美元的非零扣款可能显示成零，核账以 API 原始值为准。不要在共享环境复制密钥，剪贴板由操作系统管理。自动刷新仅用于首页余额，后台刷新请求不续期。客户端在 30 分钟无用户交互后尝试注销。服务端会话过期和撤销检查始终生效。密钥写请求失败后请刷新核对，不会自动重发。

### 验收范围

core 用于 HTTP 契约与反序列化，flow 用于控制器、双语排版和点击区域，build 用于本地构建与加载。core 和 flow 分别使用根库的 client 与 flow 模块运行原生测试。build 使用根包二进制目标。这些测试无法确认 WASM 能否编译、浏览器键盘和剪贴板权限、实际 CJK 列对齐、HTTPS 加载和浏览器端端到端流程。

浏览器验收须另测 Chrome、Firefox 和 Edge 的缩放、调整窗口、语言切换、粘贴和键盘操作，使用两个客户验证跨标签会话变更，核对三段用量、输入缓存和收费，确认密钥在隐藏或超时后消失。只使用测试账户。不得把含密钥或密码的页面写入截图或日志。


### 运营端 Ratzilla 桌面界面

同一个编译包在两个不同的 HTTPS 主机上分别提供资源。客户站点只挂载 /console/，运营站点只挂载 /ops/。运营页面独立处理输入、会话和请求，仅允许本域运营接口。界面为中文，采用键盘操作。该页面与客户页面目前只能验证原生控制器和接口，尚缺浏览器实测。

- 运营登录页输入 admin 或已授权的 ops 账号。按 Tab 切换，粘贴该账号的临时口令，按 Enter 登录。口令不会显示在页面上。
- 1 近 24 小时，2 用户，3 渠道与模型，4 价格，5 异常单，6 审批，7 待结算，8 健康。左右键切换栏目，上下键滚动，PgUp / PgDn 翻页，R 刷新。
- 按 Esc 退出。隐藏页面或空闲 15 分钟会锁定本地内容，尝试注销会话。退出未确认时，不能根据页面已清空推断服务器会话已撤销。
- 异常单页按上下键将目标单移到首行。仅当操作方向已经明确时，按 N 打开申请。释放中断只允许原单整笔释放，结算中断只允许按已确认金额补结。金额为零时仍按补结处理。用量缺失保持只读，禁止据此推断收费或释放。
- 异常单申请和复核仅支持 1 至 64 字节的请求号。凭据编号为 1 至 96 字节。两者只允许 ASCII 字母、数字及 `.-_:/`，不得以 `sk-` 开头。凭据编号不得与请求号或冻结标识相同。其他格式的单据请用运营 SDK 或 API 核验。
- 请用独立凭据核对客户、冻结金额、请求号和处理方向。手动输入独立凭据编号，按 Tab 后重输完整原请求号。两栏均不回显，不接受粘贴。按 Enter 提交后记录审批单号，再按 6 核对。申请本身不会改动余额。若结果未确认，请先核对原单，勿重复申请。
- 审批页可复核其他运营账号提交的充值、未完成释放和已确定金额的补结申请。仅可复核客户编号符合本系统格式的单据。须另行核对开户信息及业务凭据。按上下键将目标单移到第一行。仅在待审批状态按 A 进入确认，按 D 进入驳回。审批权限始终由服务端校验。
- 用独立业务凭据核对客户、金额、申请人和单号。手动输入完整原凭据编号，按 Tab 后输入审批单号的数字部分。确认操作方向后按 Enter 提交。原凭据编号区分大小写，不回显，不接受粘贴。按 Esc 取消，再按 R 重新读取。
- 复核只携带原审批单号。收到结果后按 R 回查。超时、冲突、切换标签或会话失效后请核对原单和账本。页面不自动重发写请求。
- 当状态为 uncertain 时，先核对原审批记录、独立凭据和客户账本。确认具备恢复条件后在审批页按 U。重新核对客户、申请人、原复核人、金额、操作方向和请求号，再输入原凭据编号和审批单号。恢复会检查账务记录，原单尚未执行且权限仍有效时可能按原申请执行。仍有疑问请按 Esc 取消。
- 充值申请、未确认用量的人工处理、客户管理和价格审核仍使用运营 SDK 或 API。客户页面不提供资金操作入口。

### 运营端原生 Rust 接口

web/core 的 operations 模块仅在非 WASM 目标编译。客户浏览器只请求 /console/v1。运营程序需要独立的 HTTPS 连接、Cookie 和 CSRF 证明。客户端无网关管理员令牌，不接受任意外部路径。Transport 由调用者实现，须锁定运营域、验证 TLS、禁止重定向和写入重试。明文口令与会话不能写入日志。

- Ops 支持角色目录、版本化授权、客户停用及恢复、密钥限额和停用、既有映射上架和下架、价格审核、资金审批及按原单恢复。只读报表返回已校验外层结构的 JSON，业务调用方应进一步校验实际字段。
- 提交充值、补结、释放必须先生成审批。复核人从 orders 读取并核对原申请，按原 id 确认或驳回。遇到超时先复查，只有状态为 uncertain 的审批可以显式调用 Recover。禁止自行构造订单或通过测试直充接口绕过审批。
- 授权和审批只接受当前会话最近读取的目录或审批页。发出写请求后即废弃对应快照，包括断连和超时。授权成功后可继续使用返回的新版本。切换运营域或会话须重新读取并核对内容。
- 独立 HTTPS 测试复用正式运营控制器，检查八项查询、充值确认与驳回、账户余额和隐藏页面触发的注销。测试不运行浏览器。

在配套交付包根目录，从源码构建并运行额外的独立检查。以下命令使用交付包的共享离线源和预编译服务。示例只接收父进程创建的本地私有管道，不得在交互终端或带日志的命令中传入任何口令。

```bash
python3 -B bin/offline.py
export CARGO_HOME="$PWD/.local/cargo"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build --offline --locked --manifest-path src/console/Cargo.toml --example console-operations-check
python3 bin/fleet-customer.py "$CARGO_TARGET_DIR/debug/examples/console-operations-check"
```

该检查启动临时数据库和独立运营账号，核对模型售价、三类偏好写后回读、禁用密钥、角色切换、旧会话拒绝、只读报表、双人复核和重复审批。模拟的是两个账号，不能验证真实人员职责分离。

若交付包中已有本地服务二进制文件，可在同一目录验证异常单。该检查在临时数据库中分别中断自动释放与超额结算，再模拟审批结果丢失。原生控制器通过两个测试账号提交、复核、按单恢复，最后核对冻结余额、计量与总账。此命令需要 PostgreSQL、OpenSSL 和 Python。下方示例优先使用交付包内的 PostgreSQL。

```bash
export PATH="$PWD/runtime/pg/root/usr/lib/postgresql/17/bin:$PATH"
DRIVER="${CARGO_TARGET_DIR:-$PWD/target}/debug/examples/console-operations-check" \
  CARGO_TARGET_DIR="$PWD/runtime" bash bin/postgres python3 bin/phase3_console.py
```
