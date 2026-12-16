# BurnCloud Console 网页资源打包

`burncloud-console-build` 使用根包的 Rust 1.100.0 工具链。以下命令在仓库根目录执行。

## 打包已有绑定文件

把命令中的路径换成已有的绑定文件目录。目录中应有 `wasm-bindgen --target web --out-name console` 生成的 `console.js` 和 `console_bg.wasm`。该模式只需本地 Rust 工具链。

```bash
cargo run --locked --offline --bin burncloud-console-build -- --package /path/to/bindings
```

## 从独立的网页工程构建

要编译源码，请指定可信的 Console 网页工程目录。工程须有自己的 `Cargo.toml` 和 `Cargo.lock`，并生成 `burncloud_console_web.wasm`。请预先安装 `wasm32-unknown-unknown` 标准库和 `wasm-bindgen` CLI 0.2.130。首次编译可能需要下载网页工程的依赖。

```bash
cargo run --locked --bin burncloud-console-build -- /path/to/console/web
```

## 输出与检查范围

构建器在输入目录下创建 `dist`。如果已有同名目录，请先移走旧版本。目录中包含上面的两个绑定文件、`index.html`、`boot.js` 和 `console.css`。页面只引用本地脚本和样式。

构建器检查文件类型、大小、JavaScript 的 UTF-8 编码和 WASM 文件头。它不验证模块逻辑。部署前请用目标浏览器通过 HTTPS 验证页面加载和操作流程。
