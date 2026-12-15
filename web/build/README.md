# BurnCloud Console 网页资源打包

`burncloud-console-build` 使用根包的 Rust 1.100.0 工具链。以下命令在仓库根目录执行。

## 构建使用统一清单的网页

安装 wasm32-unknown-unknown 标准库和 wasm-bindgen CLI 0.2.130。指定可信的 Console 工程根目录。目录中必须有 `Cargo.toml`、`Cargo.lock` 和 `web/`。根库须生成 `burncloud_console.wasm`。以下命令编译该模块并将网页发布到工程的 `web/dist`。

```bash
cargo run --locked --bin burncloud-console-build -- --console /path/to/console
```

离线使用前可在目标工程内执行 `cargo fetch --locked`，或配置完整的离线源。

## 打包已有绑定文件

把命令中的路径换成已有的绑定文件目录。目录中应有 `wasm-bindgen --target web --out-name console` 生成的 `console.js` 和 `console_bg.wasm`。已编译的构建器在该模式下不调用 wasm-bindgen。若使用以下 Cargo 命令，仍需准备根包的依赖。

```bash
cargo run --locked --bin burncloud-console-build -- --package /path/to/bindings
```

## 兼容旧版独立网页工程

此模式只适用于单独维护的旧版网页工程。请指定可信的工程目录。工程须有自己的 `Cargo.toml` 和 `Cargo.lock`，并生成 `burncloud_console_web.wasm`。请预先安装 `wasm32-unknown-unknown` 标准库和 `wasm-bindgen` CLI 0.2.130。首次编译可能需要下载网页工程的依赖。

```bash
cargo run --locked --bin burncloud-console-build -- /path/to/legacy-web-project
```

## 输出与检查范围

使用 `--console` 时，构建器在仓库的 `web` 目录下创建 `dist`。其余模式在输入目录下创建 `dist`。如果已有同名目录，请先移走旧版本。目录中包含上面的两个绑定文件、`index.html`、`boot.js` 和 `console.css`。页面只引用本地脚本和样式。

构建器检查文件类型、大小、JavaScript 的 UTF-8 编码和 WASM 文件头。它不验证模块逻辑。部署前请用目标浏览器通过 HTTPS 验证页面加载和操作流程。
