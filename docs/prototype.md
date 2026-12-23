# 运行示例与验证框架

[框架首页](../README.md) · [组件规范](components.md) · [架构与扩展协议](architecture.md)

[字体实验室](../examples/studio/) 是独立的 Cargo 消费者，不是 Rui 的入口或运行时依赖。它只依赖 `rui` 和构建期的 `rui-build`。新应用直接按首页接入，不需要复制示例。

## 片段库

```sh
cargo run --locked -p rui-notes -- "$HOME/rui-notes.json" "$HOME/rui-other.json"
cargo test --locked -p rui-notes
```

[片段库](../examples/notes/) 接收一个或多个专用 JSON 文件，每个文件对应一个窗口，草稿、快捷键和关闭保护互相独立。[启动入口](../examples/notes/src/main.rs) 在开窗前预读所有文档，规范化父目录后拒绝重复路径，末级符号链接仍会被拒绝。预检不保证原生开窗失败时回滚，也不识别硬链接等别名。运行中不要在不同窗口打开同一个文件并发编辑。

新建、输入、保存，重开同一文件，再通过标题或内容搜索并修改。搜索只过滤左侧列表，不改文件。删除先改草稿，「放弃修改」只有在明确确认后才恢复上次成功保存的整份文档。取消或提示框失败时保留草稿。打开或另存成功后，原窗口标题更新为当前文档路径。未保存、选择路径、等待确认和读写文件期间都拦截普通关窗请求。

macOS 的「文件」菜单沿用当前文档的命令。「隐藏片段库」保留窗口和草稿；可从[系统状态栏](windows.md#macos-状态栏系统托盘)请求恢复上一次活动的窗口。从应用菜单或状态栏退出时，若另一个窗口有未提交的编辑，应用会请求激活那个窗口，而不是退出。此保护不能拦截系统强退。

在编辑框获得焦点后，可用 ⌘S 保存、⌘O 打开、⇧⌘S 另存为（其他平台用 Ctrl 替代 ⌘）。「打开」只在当前文档干净时可用，选择已有片段文件后切换；取消或读取失败保持原文档。「另存为」仅创建新文件，目标已存在时拒绝覆盖；成功后继续编辑副本。路径选择和磁盘操作分别由[运行时对话框与后台任务](components.md#文件选择和键盘命令)完成。

- [组件](../examples/notes/src/Notes.rui) 为每条记录和每次恢复使用不同的编辑器身份，避免把撤销历史带到另一条记录。保存提交不可变快照，完成前不允许再次保存或放弃；这期间可以继续输入，后续修改仍需再次保存。
- [存储](../examples/notes/src/storage.rs) 面向单写者，限 200 条记录和 1 MiB 文件。标题保持单行，正文可多行。无版本号的旧格式保持严格单行校验；正文包含 LF 或制表符时写入 `version: 2`，旧程序会拒绝而不是截断新版文件。删去全部换行与制表符并保存后恢复旧格式。拒绝未知版本、显式 null 和正文 CR。拒绝符号链接、损坏内容、未知字段和不兼容的文本。先写同目录临时文件，再提交；新建不覆盖已有文件，更新前比较原始字节。比较与替换之间没有跨进程锁，不支持多个进程同时编辑同一文件。
- [端到端测试](../examples/notes/src/tests.rs) 通过 GPUI 测试窗口实际输入、点击，写入临时文件，再用新的应用实例读回。另有保存失败和重试、删除和丢弃、保存途中继续编辑的测试。独立验收脚本还会把客户端单独复制到工作区之外，重新链接并运行同一套测试。

## 字体实验室

仓库指定 Rust 1.100.0。在仓库根目录执行：

```sh
cargo run --locked -p studio
```

如果环境通过 `RUSTUP_TOOLCHAIN` 覆盖了仓库版本，可用 `cargo +1.100.0 run --locked -p studio`。首次构建需要下载 GPUI 及其依赖。macOS 使用 GPUI 的 `runtime_shaders`，无需额外安装离线 Metal 编译器。旧版原型在 Windows 11 x64 上使用 MSVC 和 Visual Studio C++ 构建工具运行过；该记录不代表新版已完成各平台桌面验证。

![原型时期的字体实验室窗口](studio.png)

点击 `−` / `+` 在 16–72 px 之间调整字号；点击「切换配色」轮换四组前景色和背景色；点击「重置」恢复 48 px 和第一组配色。修改组件后需要重新构建。

## 示例结构

[构建脚本](../examples/studio/build.rs) 将组件发现和编译交给 `rui-build`。[窗口入口](../examples/studio/src/main.rs) 只引入生成的组件、设置窗口参数并调用 `run`。`Studio.rui` 在顶层声明 `State` 及其方法，`fn Studio() -> View` 在末尾用 `return (...);` 返回模板。无需再手写 GPUI 的 `Render` 实现。

[Studio.rui](../examples/studio/src/Studio.rui) 使用 [Brand.rui](../examples/studio/src/Brand.rui) 和[普通 Rust 配色模块](../examples/studio/src/theme.rs)。状态测试保留在 `Studio.rui` 顶层的 `#[cfg(test)] mod tests` 中。

## 自动化验证

```sh
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --locked -p studio
```

[语法测试](../crates/rui-syntax/tests/parser.rs) 验证模块项、组件函数、局部语句、对象表达式、嵌套控制流与位置，并检查旧格式被拒绝。[编译器测试](../crates/rui-compiler/src/tests.rs) 验证注册表、IR、事件、样式顺序和诊断。[消费者测试](../tests/consumer/src/interaction.rs) 在 GPUI 测试窗口中发送鼠标和键盘事件，覆盖独立实例、属性更新、插槽归属、按键重排、焦点与光标、受控输入、外部控件、异步取消和卸载。重复键测试会有意产生诊断。消费者只在测试时直接依赖 GPUI 的 `test-support`。完整源码包检查见[版本验收](release.md)。

## 工作区外的编译与诊断回归

```sh
cargo +1.100.0 xtask standalone
```

[独立验收工具](../xtask/src/standalone.rs) 自动构建本地 `cargo-rui`，从 Cargo 构建消息中定位唯一的插件可执行文件（目标须能在本机运行）。再从首页提取接入示例，在含空格的临时目录中创建独立 Cargo 工作区。它调用真实的 `cargo rui check`，验证新增和删除模块、中文前缀、重复值、CRLF、文档注释、嵌套目录、缺少字段、借用、事件及样式错误位置。对刻意写错的组件，只有退出码和诊断内容均符合预期才显示 `[PASS]`。随后修复组件，链接使用独立模板与原生控件的应用，并单独构建、测试片段库。

工具还会验证 `cargo rui new` 生成的独立项目与[组件工作台](kit.md#主题和工作台)，检查重复创建不会覆盖用户编辑，且不改外层清单。默认用随包锁文件初始化临时项目。`cargo +1.100.0 xtask standalone --fresh` 不预置锁文件，单独验证全新依赖解析。缓存完整时可设置 `CARGO_NET_OFFLINE=true`，但离线索引不完整时全新解析可能失败。测试只共用编译产物缓存，不会改动用户项目或安装全局 Cargo 命令。

## 验收边界

- 应用接入：按首页在工作区外的新 Cargo 包中构建。增删组件后重新构建，确认模块索引更新。未知静态类应报告 `.rui` 路径和行列；传错 Props 类型应由 rustc 拒绝，当前可能指向生成文件。
- 真实桌面：测试窗口不能替代真实桌面的输入法、高 DPI、无障碍和性能验证。Linux 依赖配置启用 Wayland，未启用 X11；目前没有新版 Windows / Linux 完整验收。
- 工具链：`cargo fmt` 不格式化 `.rui`；调整返回模板的缩进请用 [`cargo rui fmt`](tooling.md#格式化与编辑器)。若 rust-analyzer 报 `OUT_DIR` 未设置，先检查构建脚本是否成功及编辑器继承的 `RUSTUP_TOOLCHAIN`；使用 mise 时可从 `mise exec -- winc .` 启动编辑器。
