# `.rui` 开发工具

[项目接入](../README.md) · [编辑器扩展](../editors/vscode/README.md) · [编译器和源码映射](architecture.md)

在 Rui 根目录运行 `cargo install --locked --path crates/cargo-rui --features local-source` 后，即可从应用目录使用下面的命令。不全局安装时，在 Rui 根目录将 `cargo rui` 换为 `cargo run --locked -p cargo-rui --features local-source --`，并按当前目录传入文件路径。

使用 rustup 时，请先进入 Rui 仓库或生成的项目目录，再执行 Cargo 命令。rustup 根据当前目录选择工具链，不会根据 `--path` 或 `--manifest-path` 切换版本。

## 查看组件的编译决定

在应用目录运行 `cargo rui check --explain`，或在工作区加 `-p <包名>`。它会运行项目自己的构建脚本，沿用 `build_with` 中注册的组件和样式；仅对信任的项目执行。每次请求都让 Cargo 重跑 Rui 构建脚本，并绕过模板增量缓存。直接调用 Cargo 时可用 `RUI_EXPLAIN=1 cargo check`，但环境值未变时 Cargo 可以复用上一次构建输出。

在 Cargo 的 `Rui plan:` 提示中，每个组件一条，位置按原始 `.rui` 路径和从 1 开始的行、列标记。括号给出自动文字方案被采用或第一个不适用的原因，不是编译错误。每个包分别统计：

- `stateful` / `stateless`：声明或未声明本地 State 的组件数；
- `projection`、`retained`：声明投影和保留边界的组件数，可重叠；
- `automatic`：实际生成自动文字路径的组件数；`text-leaves` 是这些组件的独立文字位置数；
- 每个文件的 `text-fields` 统计接收方声明的文本字段，`text-candidates` 统计传给导入组件、可能被按文本读取的路径，`owned-values` 统计内置编辑器的显式移交。接收方宏展开后才能确定候选是否转换。静态站点数不能用于推算分配次数。
- `text-values`：[普通构建中可复用的字符串值位置数](reactivity-design.md#普通构建中的文字值复用)，不计入独立视图或跳过通知的组件数；
- `routed-click`：生成独立点击路由的保留按钮组件数。它与自动文字无关，因而无状态按钮可能同时显示 `stateless component` 和 `routed-click=true`。

这里统计的是生成代码，不是运行时缓存命中率、绘制次数或性能收益。显式投影、动态布局和第三方控件沿用各自的更新路径，无需为提高自动文字比例改写业务代码。

### 允许独立转发的保留按钮

[ForwardAction](../tests/consumer/src/ForwardAction.rui) 是一份可编译的最小示例。只有在组件只声明 `#[derive(Clone)]` 的 Props（可另派生 Default）、无其他模块项、局部语句和自定义析构，且只把 `pub on_click: rui::Callback` 或 `Option<rui::Callback>` 原样交给根内置 `button` 时，编译器才尝试生成独立点击路由。其余字段须为公开的 String、bool 或整数；按钮接受静态样式、静态子文本，label 和 disabled 可以使用字面量或直接读取非事件字段。路由按实例、站点和行键隔离；更换处理器不会把已触发的任务改投新目标，切换有无处理器仍更新界面。

不满足这些条件的 `#[rui::retained]` 仍要求 Props 实现 PartialEq。Callback 不提供相等语义；复杂交互组件请保留普通构建，或把直接转发的按钮拆出来，不要用永远返回 true 的比较跳过更新。

## 新建项目

安装 CLI 后，在自己的项目目录执行 `cargo rui new my-app`，然后 `cd my-app`、`cargo run`。新应用拥有自己的工作区。

- **独立发布版**（默认构建）：内嵌模板，离线即可生成项目。清单中的三个依赖固定 Git Tag 和相同精确版本。首次构建需要该 Tag 已在 GitHub 发布且网络可用；提交应用生成的锁文件。安装方式见[发布说明](../RELEASE.md)。
- **本地开发版**（`local-source`）及完整 SDK：将源码绝对路径和与 CLI 一致的精确版本（如 `=0.4.0`）写入三个 Rui 依赖，复制锁文件作为基线。尚未推送版本 Tag 的本地开发请使用此方式，不要删除依赖的源码树。

- **单文件源码版**：从工作树运行 `cargo install --locked --path crates/cargo-rui --features embedded-source`。只需搬走该 CLI。建项时在应用的 `vendor/rui` 写入八个 Rui 包、图标许可及工作区清单，使用精确版本及相对路径，不依赖 Git Tag。首次运行 `cargo rui check` 更新应用锁文件，之后提交整个 vendor 和 Cargo.lock，可移动整个项目再用 `cargo rui check --locked`。不含 Rust、系统库和第三方依赖；完全离线构建需预热 Cargo 缓存。不同项目独立保存源码，升级 CLI 不会改写既有项目。

三种构建均优先采用显式指定的 `--rui-path`。同时启用两项特性时，`local-source` 优先。省略路径时，仅本地开发版和 SDK 会依次查找随 SDK 一起搬迁的源码、当前目录所在的 Rui 源码工作区、编译 CLI 时所在的源码树。绝对路径模式下移动仓库后须重新指定路径，已生成项目不会自动更新。

仓库内执行 `cargo build --locked --release -p cargo-rui --features embedded-source`，再执行 `python3 .github/scripts/embedded.py target/release/cargo-rui`（Windows 加 `.exe`）。测试使用临时目录与离线模式，检查搬迁前后版本、诊断、构建、发布包及 Live。可在末尾追加目标缓存目录加速复测。

## 发布构建与本机应用包

在应用根目录运行 `cargo build --release`。开发时 `cargo run` 生成的是调试产物，不能用来估计交付大小。0.2.1 起，`cargo rui new` 从 Rui 根清单带入下面的发布配置。**已有应用不自动改变**，如需启用，请在自己工作区根清单中合并这些项，不能写在成员或依赖包中。

```toml
[profile.release]
opt-level = "z"
lto = "fat"
codegen-units = 1
strip = "symbols"
```

完整链接优化让未使用的代码更容易被剔除，代价是链接更慢、峰值内存可能增加。`z` 偏向体积，会关闭循环向量化；运算密集型应用可改为 `s` 或 `3` 并按实际负载评估。需要符号化崩溃栈的项目应调整 `strip` 并保留调试信息。这里没有把 panic 改成 abort，也没有改变开发构建。

### 应用名称与图标

在**应用包**的 `Cargo.toml` 旁放一份可选的 `Rui.toml`，不会向上查找工作区配置。新项目已生成示例标识符，改为自己的值即可。版本取自 Cargo 的包版本，显示名称不改变可执行文件名或窗口标题。

```toml
[app]
name = "我的应用"
identifier = "com.example.my-app"

[bundle]
icon = "resources/app-icon.png"
```

- 早期预览版迁移：从 `Cargo.toml` 移除 `[package.metadata.rui]` 和 `[package.metadata.rui.bundle]`，把内容分别移到 `Rui.toml` 的 `[app]` 和 `[bundle]`。保留旧表会报错，不会隐式合并。
- 只支持上面三个字段。普通应用可以不提供配置；已有二进制包建议保留空的 `Rui.toml`，否则 Cargo 为检测其首次创建，会在每次构建时重新运行构建脚本。
- 程序图标是正方形 PNG，推荐 1024 × 1024，接受 16–4096 像素、最多 16 MiB。路径以应用包根目录为基准，以 `/` 分隔，不接受绝对路径、`..`、符号链接和特殊文件。不设置就不生成自定义图标。
- `resources/` 是推荐位置，不会整目录收进应用。程序图标由打包工具或 Windows 构建助手读取；[托盘图标](windows.md#macos-状态栏系统托盘)由应用传入字节；界面图片和 SVG 图标仍放在 [src/assets](components.md#窗口与资源)。参见[工作台配置](../examples/workbench/Rui.toml)。
- `name` 可含中文和空格，不接受路径分隔符、保留文件名、首尾空白或前导点。`identifier` 至少两段，以点分隔，每段以 ASCII 字母或数字开头，其余允许字母、数字、短横线。未知字段、类型错误直接报错。

### macOS

打包时 `Info.plist` 的 `RuiPackageVersion` 保存 Cargo 完整版本（含预发布和构建标记），`RuiCLIVersion` 保存打包 CLI 的版本。系统使用的 `CFBundleVersion` 和 `CFBundleShortVersionString` 仍为三段数字。

安装本版 CLI 和 Apple 命令行工具后，在可信的应用目录运行（Cargo 会运行构建脚本）：

```sh
cargo rui bundle
# 或显式选择清单并覆盖这一次的配置
cargo rui bundle --manifest-path Cargo.toml --name "我的应用 Beta" --identifier com.example.my-app.beta --icon resources/beta.png
```

`--manifest-path` 仍指向 Cargo 清单，命令行同名参数优先于同目录的 `Rui.toml`。必须提供标识符，名称默认取 bin 名。`--bin` 选择入口，默认与包同名；入口名以 ASCII 字母或数字开头，其余仅支持 ASCII 字母、数字、下划线和短横线。默认输出到 Cargo 目标目录的 `bundle/<显示名称>.app`，用 `--out-dir` 改目录。已有文件、目录或符号链接都不会被替换。

命令使用应用自己的 Release 配置，检查实际产物的平台和架构，把 PNG 转成十个 1×/2× 槽位的 ICNS，写入 Info.plist（版本取三段数字），再临时签名并校验。不收集外部动态库，不访问开发者账号、不公证、不上传，**不等于可对外分发的 Developer ID 签名**。

`cargo rui dev --restart` 或 `--live` 启动的预览会使用配置的程序图标。更改配置或 PNG 后，`--restart` 等构建成功再替换预览，`--live` 提示重建。普通 `cargo run` 不负责设置 macOS 程序图标，正式应用使用包内资源。

### Windows

在 Windows 主机上为 Windows 构建时，原有 `rui_build::build()` 和 `build_with` 会读取相同的配置。配置任一字段即写入 EXE 的 VERSIONINFO；配置图标时再生成 16–256 像素十档 ICO，使用 GPUI 读取的图标组 1。名称和内部标识符缺省时取包名。版本数字各段需在 0–65535，版本字符串保留完整 SemVer。

使用 `cargo build --release`，需要可用的资源编译器（MSVC 通常由 Windows SDK 提供）。未配置时不生成这些资源。非 Windows 主机交叉构建不会运行此后端；`cargo rui bundle` 目前不生成 Windows 安装包。

### Windows 与 Linux 便携包

`rui-app.json` 的 `version` 是应用完整版本，`rui_cli_version` 是生成此包的 CLI 版本，不代表应用依赖的运行时版本。

在目标系统运行 `cargo rui bundle [--bin desk] [--out-dir out]`（方括号表示可选）。要求在应用 `Rui.toml` 设置 `app.identifier`，显示名称默认取 Cargo 包名。不要传 macOS 专用的名称、标识符或图标覆盖参数。

默认生成 Cargo 目标目录下的 `bundle/<bin>.tar.gz`，拒绝覆盖。归档只有 Release 可执行文件（Windows 带 .exe）和 `rui-app.json`，后者记录名称、标识符、完整版本、系统、架构和入口。仅支持 x86_64 / aarch64，检查 Cargo 包身份和 PE/ELF 格式与架构，不验证目标机驱动、ABI 或动态库可用性。应在正常本机构建环境使用，不要通过 Cargo 配置改为交叉目标。

这是便于解压和搬迁的应用包，不是安装器，不会复制动态库、外部文件、创建快捷方式或签名。目标机仍需相应的系统依赖。Windows EXE 的资源规则同上。先在干净目标机解压、启动，并单独验证应用自身创建的用户数据；删除解压目录不会自动删除数据。

## 保存时预览

```sh
cargo rui dev --live
```

默认使用当前目录的 `Cargo.toml`，不向上查找。若从其他目录运行，请用 `--manifest-path path/to/Cargo.toml` 指定**应用包**的清单，不能指定虚拟工作区。默认二进制名与包名相同；多个入口用 `--bin 名称`。只对信任的本地工程运行，Cargo 会运行构建脚本。关闭预览窗口可结束会话。

`--live` 只支持以下两类改动，保存后直接重绘并保留状态：

1. **返回模板中的静态文本节点**。在 [Starter](../examples/starter/src/App.rui) 里先添加一条清单项。保持窗口打开，把「临时清单」改成「今天的清单」，保存后检查列表和开关状态。`label="..."` 是属性，`{title}` 是 Rust 表达式，都不是静态文本节点。
2. **核心标签上只含内置工具类的静态 `class` 字符串**。例如把 `scroll` 的 `gap-1` 改为 `gap-2`，或修改内置 `button` 的 `hover:bg-[#334455]`。字符串数组、原生扩展类和组件自定义属性不在此列。

其他改动需要重建，`--live` 按改动位置处理：

- **修改 `.rui` 中返回模板括号外的 Rust 逻辑**，如顶层辅助函数或组件函数里的 `let` 计算，CLI 会提示重建并停止旧预览，避免继续显示旧计算结果。重新执行上面的 `--live` 命令构建并启动，内存状态不会保留。
- **修改模板内部的结构、表达式、其他属性，或修改外部 `.rs` 文件、嵌入图片或 SVG 资源、模板文件集合**，CLI 会保留最后一次有效预览并提示重建。撤销改动可继续预览；要应用改动，先退出再重新执行 `--live`。

**工作机制**：构建助手只对指定包启用特殊编译，记录此次实际编译的源文件。编译和监听共用 AST 走访，按文件及源码顺序编号，比较每个位置的类型和所有非替换区的原文。通过后原子替换本次会话私有的 JSON 数据。调试运行时后台读取更新，在应用范围换入快照并刷新，模板渲染按作用域读取同一份不可变数据；不加载新机器码。普通构建不插入替换点，Release 不启动监听器。

另两种模式：

- `cargo rui dev` 仅监听并构建，不启动或结束客户端。
- `cargo rui dev --restart` 运行独立预览，构建、准备副本或启动失败时保留旧进程，启动成功再回收上一进程。Windows 从产物同目录的独立副本启动，避免占用 Cargo 的 EXE；正常退出或 Ctrl+C 时等待子进程退出并清理副本。**会丢弃内存状态，不能依赖关窗保护**，不要用它处理未保存的真实文档。与 `--live` 互斥。

监听范围为当前包的 `Cargo.toml`、`Rui.toml`、配置的程序图标、构建脚本及 `src` 内的 Rust、Rui 和 TOML 文件，也包括 `src/assets` 下的 SVG、PNG、JPEG 和 WebP。普通 dev 和 `--restart` 按资源内容感知新增、替换、删除和改名；`--live` 不替换嵌入资源。清单改名后，默认二进制名跟随新包名；显式 `--bin` 始终保留，即使它恰好等于旧包名。构建期间改动清单时，`--restart` 会丢弃过期结果，`--live` 要求重新启动。

默认监听包根的 `build.rs`；设置 `package.build = "tools/register.rs"` 则监听指定文件，`build = false` 关闭构建脚本监听。支持从缺失状态补建脚本或图标。使用普通的包内相对路径，不含 `..`，不经符号链接。其他脚本路径不扩大监听范围：普通 dev 提示手动重启，`--live` 拒绝启动。运行中改动注册脚本，`--live` 保留最后有效预览，不向旧进程发布新模板。外部依赖或其他目录的资源变化需手动重启。

Cargo 可能在源码时间戳未更新时复用旧的构建脚本程序。普通 dev 和 `--restart` 若发现同一脚本内容变了、修改时间却未超过旧脚本或上次构建结束时间，会暂停构建并保留已有预览。重新保存脚本、使修改时间更新即可恢复。如果在启动监听之前就保留时间戳替换过源码，请先自行清理并重建受影响的包。

## Rust 表达式补全评估

**当前未集成 rust-analyzer。** 2026-12-23 在 macOS arm64 用 Rust 1.100.0 自带的 rust-analyzer 和仓库外中文路径的 `cargo rui new` 项目做了 JSON-RPC 对照。先在可信临时应用里 `cargo check`，再将实际生成的 `App.rs` 原样复制为 `src/projection.rs`，在临时入口显式声明 `mod projection;`。这是实验用的模块归属，不是建议项目维护第二份源码，也没有证明 rust-analyzer 能自动发现 `OUT_DIR`。

两个语言服务分别打开原始 [Starter 模板](../examples/starter/src/App.rui)；另让 rust-analyzer 打开生成模块。关闭自动检查、构建脚本和过程宏，等待服务就绪后，在 `state.` 之后请求 `textDocument/completion`。

| 请求位置与操作 | 本次结果 |
| --- | --- |
| 原始模板局部语句和 Switch 的 checked 表达式 | Rui LSP 与直接将模板交给 rust-analyzer 都未给出 Rust 成员 |
| 生成模块的 `state.completed()` 方法名之前 | 14 项，含 `completed`、`can_add` |
| 生成模块中对应 `checked={state.dark}` 的 `dark` 之前 | 18 项，含 `dark`、`draft`、`items` 和上述方法 |
| 仅在模板缓冲区给 State 增加 `probe_only` | 生成模块的候选未变化 |
| 手动同步生成模块的未保存字段，并将属性值截断为 `state.` | 同模块的 provide 表达式能看到 `probe_only`，不完整的属性表达式为 0 项 |
| 仅在生成缓冲区的属性光标后补临时标识符 `__rui_cursor` | 19 项，含 `probe_only`；磁盘源码未变 |

结论：可以继续试验**受信任工作区显式启用的内存投影**，不应直接转发 `.rui` 或在默认 LSP 里执行 Cargo。当前[诊断映射](../crates/rui-sourcemap/src/lib.rs)按生成词元反查原文，不能直接用于零宽光标和未保存版本。投影必须能恢复不完整表达式、双向转换 UTF-8 字节与 UTF-16 编辑位置、移除占位符并替换原词元；本次 `dark` 候选返回的是零宽插入，照搬会重复后缀。过期、歧义或越出投影的编辑应丢弃。以上是单个应用的可行性验证，不是编辑器功能承诺。

## 格式化与编辑器

[Winc 插件](../editors/winc/README.md)支持本地高亮、代码片段和可选的 `cargo-rui lsp`。Winc 和 [VS Code 插件](../editors/vscode/README.md)共用同一语言服务器。升级 Kit 后请同步更新 PATH 中的 CLI。

CLI 为匹配当前版本的生成项目提供 `rui::primitives` 的 Region、Surface、Layer、Scroll 等组件属性和事件补全，支持重命名导入。声明来自构建 CLI 时嵌入的对应源码，不跟随外部 SDK 路径。`rui_kit::VirtualList::Projected` 支持别名补全，不注册同名顶层组件。旧版 `rui_kit::primitives` 仅作兼容，泛型片段的数据类型仍由 Rust 编译器检查。

```sh
cargo rui fmt --check src/App.rui
cargo rui fmt src/App.rui src/Settings.rui
cargo rui lsp
```

`fmt` 接收显式文件列表，只调整组件函数末尾 `return (...);` 内的模板缩进。根元素的基础缩进为 8 个空格，每深入一层再加 4 个空格。不重排顶层 Rust 模块项、函数签名、局部语句、Rust 表达式、文本内容或多行字面量。写入前重解析并验证；不支持的输入会报错。`--check` 不写入，发现差异或无效输入时返回非零。

`lsp` 通过标准输入输出服务编辑器，不是交互式终端命令。使用全量文档同步与 UTF-16 位置，提供语法诊断、标签补全（含 `slot`、`fill`）、文档符号和相同的格式化。

在 `<input ` 后补全属性时，详情会标明必填的 `value`、`onInput` 和可选的 `placeholder` 等。核心标签的候选取自内置控件契约，无需打开工作区或执行构建脚本。`class` 和 `style` 可同时使用，子内容不作为 `children` 属性提示；已填 `on_input` 时不会再提示 `onInput`。

完整文档与构建、Live 共用不依赖元素注册表的检查：钩子位置和签名、保留名、投影误读及插槽消费限制。初始化函数使用 `fn(&Props) -> State`，投影函数使用 `fn(&State) -> Output`。不要在同一项上混用 `#[rui::init]`、`#[rui::project]` 或 `#[rui::retained(...)]` 与 `cfg` / `cfg_attr`，也不要把这些标记放进 `cfg_attr`；可在函数内部或辅助函数中做平台选择。含组件的目录必须是 Rust 2024 可直接使用的模块名，例如将 `src/gen/App.rui` 改为 `src/generated/App.rui`。残缺编辑只提供容错轮廓和语法提示，不尝试执行项目注册代码。

在 `.rui` 文件顶层写 `use crate::widgets::Card as Panel;` 后，悬停返回模板中的 `<Panel>` 或 `</Panel>` 可查看原组件签名和说明，跳转定义定位到 `src/widgets/Card.rui` 中 `fn Card() -> View` 的函数名 `Card`。组件说明写在顶层公开的 `Props` 声明上，属性和事件说明写在相应字段上。只读取静态文档（`///`、`/** … */` 或 `#[doc = "…"]`），不展开 `include_str!` 等宏。标签列表不批量读取组件，编辑器请求 `completionItem/resolve` 时才加载所选标签的详情。

在 `<Panel ` 后补全 `Props` 的 `pub` 和 `pub(crate)` 字段，跳过已填写项。编辑器和编译器共用 `rui_compiler::describe_prop` 读取声明。悬停和补全详情显示同一份字段类型、说明以及声明中的 `#[rui::default]` 或 `#[rui::default(表达式)]`，不求值；`Option<T>` 本身不代表可省略。Kit 原生组件显示的 `#[builder(...)]` 仅为原生接口提示，不是模板默认标记。

`on_save_now: rui::Callback` 和相应的 `Option` 默认提示 `onSaveNow`，输入 `on_` 仍可补全原字段名；两种拼写均可悬停并跳到原字段。事件名是基于类型拼写的候选，不用于证明类型或回放资格；普通 `on_sale: bool` 保留原名。已打开文件以编辑器内容为准，关闭后重新读取磁盘。

跨文件能力只使用初始化时 `workspaceFolders`（未提供时用 `rootUri`）授权的本地 `file:///` 目录。本包按显式 `use crate::…` 路径逐级查找，支持分组和别名。另支持**同一授权根内的直接路径依赖**：例如清单 `[dependencies]` 声明 `ui-kit = { path = "../kit", package = "widget-lib" }`，组件使用 `use ui_kit::Badge as Panel;`。目标库须使用常规 `src/lib.rs`，在根调用 `rui::components!()`，或在内联模块调用并通过 `pub use templates::Card as Badge;` 明确导出。跨包仅暴露 `pub` 的 Props 及字段。示例：[使用方](../tests/consumer/src/Extensions.rui) → [组件库](../tests/widget-lib/src/StepButton.rui)。

支持成员声明 `widget-lib.workspace = true`，从[工作区清单](../Cargo.toml)的 `[workspace.dependencies]` 解析相对路径。工作区根和目标库都须在同一授权根内，成员须匹配 `members` 且不匹配 `exclude`；不解析显式的 `package.workspace` 重定向。

**脚手架的外部 Rui Kit**：在新项目中写 `use rui_kit::{Button as Action, Checkbox};`，在 `<Action ` 后可补全 `label`、`onClick` 等属性，悬停 `<Checkbox>` 或 `onChange` 可查看组件版本或回调类型。CLI 从[随版本嵌入的 Kit 声明](../crates/cargo-rui/src/lsp/completion/kit.rs)按需提取公开字段、文档及默认标记，支持模板和原生组件，**不读取外部源码，也不伪造定义跳转**。此信息描述 CLI 配套版本，而非对本地修改或实际依赖解析结果的验证。

只匹配当前 CLI 生成的直接依赖形式：官方 Git 地址、同版 `v版本` Tag 和精确版本，或 `rui`、`rui-kit`、`rui-build` 三者位于同一个 `crates` 目录的绝对路径且都声明同版精确版本。旧版生成的本地项目如需提示，可先核对 SDK 版本再补全这三个版本约束。来源不匹配、版本不确定、当前包清单带 `patch` / `replace` 或存在同名目标平台依赖时不使用静态提示。静态提示不会解析上层工作区的依赖覆盖，以实际 Cargo 编译诊断为准。相对路径依赖只查上文授权的真实源码，找不到或解析失败不会退回静态声明。将 SDK 和应用分别加入编辑器工作区也不会扩大单个包的授权根。

解析不跟随链接、不穿过嵌套包、不扫描同名文件、不执行 Cargo、宏或 `build.rs`。清单上限 128 KiB，目标源码上限 512 KiB。通配、条件导入、任意重导出、类型别名、可选或传递依赖、其他远程包不在支持范围内。绑定被遮蔽、目标缓冲区损坏或路径不明确时不猜测。悬停、补全详情（含 `completionItem/resolve`）与定义跳转使用同一套解析，不能替代 Rust 表达式的类型检查。

在当前包的 `.rui` 中输入 `rui::asset!("图标/")`，光标位于引号内时可按区分大小写的前缀补全 `src/assets` 下的资源相对键。`<image src="…"/>` 和 `<icon path="…"/>` 的字面量分别补全位图和 SVG；识别到随附的核心或 Kit `Icon` 组件时也会补全 SVG。`image` 的 `fit` 提供五种模式候选。选中后替换整段键，保留引号；不解析原始字符串、转义、宏别名或其他宏内的参数。只在初始化授权范围内按需枚举文件名，不读取资源内容，绘图有效性仍由构建检查。目录缺失、含链接或嵌套包、键非法或大小写冲突时不返回候选；单次最多遍历 32 层子目录、4096 个条目，相对路径总计不超过 512 KiB。

[Rui Kit 内置图标](kit.md#内置图标)另用 `name="rui:search"`。补全来自 CLI 内置的名称索引，不扫描应用目录。匹配的 `rui_kit::Icon` 导入（含别名）支持此功能，普通 `rui::Icon` 仍只提供 `path`。

拼错内置名称会在编辑器里标记整个字符串（UTF-16 范围）。候选列表不带图片；请求补全详情或悬停在已知名称上时，CLI 才用内置 SVG 生成 48×48 PNG。支持 Markdown 数据图片的客户端可显示缩略图，其他客户端可查看示例代码。预览不读取自定义文件、URL 或客户端传入的 SVG，应用本身仍按需嵌入图标。Live 可更新相邻的文字，但修改静态图标需要重新构建；被拒绝的修改不会污染上一版预览。

Rust 类型、借用检查、自定义标签和静态工具类的完整校验仍请用 `cargo rui check --all-targets`。VS Code 高亮依赖 TextMate 语法，编辑器扩展需要 Node.js，桌面应用与 CLI 不需要。
