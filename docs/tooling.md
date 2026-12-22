# `.rui` 开发工具

[项目接入](../README.md) · [编辑器扩展](../editors/vscode/README.md) · [编译器和源码映射](architecture.md)

在 Rui 根目录运行 `cargo +1.100.0 install --locked --path crates/cargo-rui` 后，即可从应用目录使用下面的命令。不全局安装时，在 Rui 根目录将 `cargo +1.100.0 rui` 换为 `cargo +1.100.0 run --locked -p cargo-rui --`，并按当前目录传入文件路径。

## 发布构建与 macOS 应用包

在应用根目录运行 `cargo +1.100.0 build --release`。开发时 `cargo run` 生成的是调试产物，不能用来估计交付大小。0.2.1 起，`cargo rui new` 从 Rui 根清单带入下面的发布配置。**已有应用不自动改变**，如需启用，请在自己工作区根清单中合并这些项，不能写在成员或依赖包中。

```toml
[profile.release]
opt-level = "z"
lto = "fat"
codegen-units = 1
strip = "symbols"
```

完整链接优化让未使用的代码更容易被剔除，代价是链接更慢、峰值内存可能增加。`z` 偏向体积，会关闭循环向量化；运算密集型应用可改为 `s` 或 `3` 并按实际负载评估。需要符号化崩溃栈的项目应调整 `strip` 并保留调试信息。这里没有把 panic 改成 abort，也没有改变开发构建。

macOS 上如需可在 Finder 打开的本机应用包，安装本版 CLI 后执行：

```sh
cargo +1.100.0 rui bundle --manifest-path Cargo.toml --identifier org.example.my-app
```

默认输出到 Cargo 目标目录的 `bundle/<二进制名>.app`，可用 `--out-dir` 指定其他输出目录。已有文件、目录或符号链接都不会被替换。`--bin` 选择指定入口，默认与包同名；入口名以 ASCII 字母或数字开头，其余仅支持 ASCII 字母、数字、下划线和短横线。标识符由点分隔，至少两段，每段以字母或数字开头，允许短横线。只对可信工程执行，Cargo 会运行构建脚本。

该命令使用应用自身的 Release 配置，读取 Cargo 实际产物路径，检查目标平台和架构，再写入 Info.plist 并进行本地临时签名和校验。版本号使用包版本的三段数字。只收录二进制和必要的包元数据，应用资源请用 `rui::Assets` 与 `include_bytes!` 嵌入；不会收集外部动态库或任意工作目录文件。需要 Apple 命令行工具，不访问开发者账号、不公证、不上传，**不等于可对外分发的 Developer ID 签名**。

## 保存时预览

```sh
cargo +1.100.0 rui dev --manifest-path Cargo.toml --live
```

指定**应用包**的清单，不是虚拟工作区。默认二进制名与包名相同；多个入口用 `--bin 名称`。只对信任的本地工程运行，Cargo 会运行构建脚本。关闭预览窗口可结束会话。

1. 在 [Starter](../examples/starter/src/App.rui) 里先添加一条清单项。保持窗口打开，修改模板中的文本节点，例如把「临时清单」改成「今天的清单」，保存。列表和开关状态应保留。
2. 修改核心标签上只含内置工具类的静态 `class` 字符串，如更改 `gap-1`。保存后直接重绘，不重启 Rust 进程。
3. 如果改了 Rust、树结构、属性、模板文件集合或其他非热更位置，CLI 保留上一次有效画面并提示。恢复原结构即可继续预览；要应用结构改动，请退出后重启。`label="..."` 是属性，不是文本节点。字符串数组、原生扩展类和组件自定义属性不会被当作可热更的样式。

**工作机制**：构建助手只对指定包启用特殊编译，记录此次实际编译的源文件。编译和监听共用 AST 走访，按文件及源码顺序编号，比较每个位置的类型和所有非替换区的原文。通过后原子替换本次会话私有的 JSON 数据。调试运行时后台读取更新，在应用范围换入快照并刷新，模板渲染按作用域读取同一份不可变数据；不加载新机器码。普通构建不插入替换点，Release 不启动监听器。

另两种模式：

- `cargo +1.100.0 rui dev --manifest-path Cargo.toml` 仅监听并构建，不启动或结束客户端。
- `cargo +1.100.0 rui dev --manifest-path Cargo.toml --restart` 运行独立预览，构建失败保留旧进程，成功后终止它并启动新版本。**会丢弃内存状态，不能依赖关窗保护**，不要用它处理未保存的真实文档。与 `--live` 互斥。

监听范围为当前包的清单、构建脚本及 `src` 内的 Rust、Rui 和 TOML 文件。不是整个工作区依赖图或外部资源监听器。依赖或资源变更时请重新启动。

## 格式化与编辑器

```sh
cargo +1.100.0 rui fmt --check src/App.rui
cargo +1.100.0 rui fmt src/App.rui src/Settings.rui
cargo +1.100.0 rui lsp
```

`fmt` 接收显式文件列表，调整模板缩进，每层四个空格。不会用字符串替换重排 Rust 表达式、脚本、文本内容或多行字面量。写入前重解析并验证；不支持的输入会报错。`--check` 不写入，发现差异或无效输入时返回非零。

`lsp` 通过标准输入输出服务编辑器，不是交互式终端命令。使用全量文档同步与 UTF-16 位置，提供语法诊断、标签补全（含 `slot`、`fill`）、文档符号和相同的格式化。

在 `<script>` 中写 `use crate::widgets::Card as Panel;` 后，可从 `<Panel>` 或 `</Panel>` 跳到 `src/widgets/Card.rui` 的根标签。在 `<Panel ` 后补全顶层 `Props` 的公开字段，跳过已填写项；`on_save_now: rui::Callback` 和相应的 `Option` 写作 `onSaveNow`，普通 `on_sale: bool` 保留原名。属性和事件也可跳到对应字段。已打开文件以编辑器内容为准，关闭后重新读取磁盘。

跨文件能力只使用初始化时 `workspaceFolders`（未提供时用 `rootUri`）授权的本地 `file:///` 目录，限最近 Cargo 包的 `src`。按显式 `use crate::…` 路径逐级查找，支持分组和别名；不跟随符号链接、不跨嵌套包、不扫描同名文件、不执行 Cargo、宏或 `build.rs`。清单上限 128 KiB，目标组件上限 512 KiB。不解析通配导入、重导出、跨包依赖、条件导入或类型别名；路径或绑定不明确时不跳转。

Rust 类型、借用检查、自定义标签和静态工具类的完整校验仍请用 `cargo +1.100.0 rui check --all-targets`。VS Code 高亮依赖 TextMate 语法，编辑器扩展需要 Node.js，桌面应用与 CLI 不需要。
