# Rui · 可行性验证（已归档）

**本项目已于 2026 年 12 月 26 日停止开发和性能优化，按当前状态归档。** 仓库保留源码、设计取舍、测试和实验数据，供研究与复现。0.4.0 停留在验证阶段，未完成正式发布验收，不建议用于生产环境。

Rui 尝试用普通 Rust 状态和 JSX 风格的模板开发原生桌面应用。验证的核心问题是，开发者能否在保留 Rust 类型安全的同时，少写界面和事件代码，并获得接近直接使用 GPUI 的更新效率。

## 为什么停止优化

当前方案的性能瓶颈在于确定一次状态变化究竟影响了哪些界面。遇到可变借用、嵌套数据、动态列表和依赖窗口状态的控件时，Rui 无法普遍、准确地追踪写入和界面读取之间的关系。为避免漏更新，框架需要扩大刷新范围，重复求值和重建部分未变化的组件，因而无法充分利用 GPUI 内置的精准更新机制。

局部优化在特定场景下有效。在 [Windows 实窗对照](experiments/fine-grained/workloads/README.md)中，输入文字时复用未变化的列表，Starter 和 Notes 的单帧绘制耗时 P95 分别下降约 69% 和 50%。Workbench 的侧栏在四轮测试中一次也未能复用。列表本身频繁变化时，收益也不稳定。

进一步优化需要同时处理依赖分析、布局、焦点、动画和缓存失效，还会增加数据比较、内存占用和长期维护成本。经过多轮尝试，项目始终未能在保持普通 Rust 写法的前提下，取得可普遍适用、性能可预测的突破。我们决定在此结束验证。

归档资料包括[读写追踪实验](experiments/fine-grained/README.md)、[固定尺寸窗口对照](experiments/fine-grained/window/README.md)、[真实应用测试数据](experiments/fine-grained/workloads/windows.csv)、[旧版控件原型](experiments/kit-prototypes/README.md)和[尚未解决的复审问题](docs/authoring-acceptance.md)。[TSX 与 QuickJS 实验](https://github.com/clddup/rui/tree/aa9611230a416075cb5ad9e685b5df921b365dd2/experiments/rui-quickjs)保留在独立分支。下文和其他文档中的路线图、发布计划与操作说明均保留为归档时的技术记录。

## 原型与运行环境

**用 Rust 写逻辑，用 JSX 风格的模板写原生桌面组件。** Rui 通过 Cargo 依赖接入，不需要 WebView、JavaScript 运行时或前端打包工具。

渲染后端采用 [GPUI](https://github.com/zed-industries/gpui)。应用不必直接依赖 GPUI、实现 `Render` 或维护事件和重绘代码。所有示例都在 [examples](examples/) 下，共用仓库根目录的 Cargo 工作区和锁文件。

[组件规范与设计边界](docs/components.md) · [共享状态与局部更新](docs/components.md#共享状态与局部更新) · [过渡、弹簧与出入场](docs/motion.md) · [运行示例与测试](docs/prototype.md) · [架构与扩展协议](docs/architecture.md)

**0.4.0 归档快照**中的 `.rui` 只支持函数组件。0.3.x 的 `<script>`、顶层裸模板及新旧混写都不能编译，没有兼容模式或自动迁移工具。见[组件规范](docs/components.md#文件模块和编译)和 [macOS 开发套件验收流程](docs/release.md#生成完整开发套件)。

**源码版**支持[八种内置标签](docs/components.md#内置控件)、[Rui Kit](docs/kit.md)、[编辑器与热更新](docs/tooling.md)、[启动与动态窗口](docs/windows.md)、[命名插槽](docs/components.md#命名插槽)、[系统剪贴板](docs/components.md#系统剪贴板)、[图片和 SVG 自动嵌入](docs/components.md#窗口与资源)和[独立组件库](docs/architecture.md#独立组件库)。本版以 macOS Apple Silicon 和随附锁文件为验收基线。见[版本范围和发布检查](docs/release.md)。

## 直接动手

使用 rustup 时，仓库和脚手架生成的项目均通过 [rust-toolchain.toml](rust-toolchain.toml) 自动选择 Rust 版本，无需修改全局默认值。首次使用可能需要下载工具链。

在 Rui 源码根目录运行，不需要安装全局命令：

```sh
cargo run --locked -p rui-workbench
```

[组件工作台](examples/workbench/src/Workbench.rui) 展示如何组合桌面控件。切换只读与禁用，比较四种尺寸的描边和加载效果，清空项目名称触发校验，或在「主题对照」里比较同一进度的深浅配色。控件参数和用法见 [Rui Kit 索引](docs/kit.md#公开组件)。

在「状态反馈」里右键进度条试用命令菜单，或在[任务记录](examples/workbench/src/History.rui)里翻页，打开再关闭「模拟加载」观察页码是否保留。在[排期](examples/workbench/src/Schedule.rui)里搜索团队、选择日期，输入工时 `6.7` 后按回车，滑块和摘要会同步为 `6.5` 小时。

在「数据与弹窗」里切换 100 或 10,000 条数据，点击表头排序，再选中一行打开备注弹窗。在[文件浏览](examples/workbench/src/FileDesk.rui)里展开目录、拖动分隔条和列宽，选中文件后在底部文件名上右键预览。示例目录和预览只保存在内存里。

[进程观察](examples/monitor/src/Monitor.rui)演示后台推送、筛选、数字排序、按键选中与展开采样说明。运行 `cargo run --locked -p rui-monitor` 使用 1,000 条模拟记录。仅在 macOS / Linux 明确追加 `-- --system` 时，示例才调用本机 `/bin/ps` 读取系统进程名、PID、CPU 和 RSS；不读取完整命令行，不提供终止进程操作。指标口径和限制见[数据组件](docs/data.md#进程观察)。

想从更小的应用开始，可以运行 `cargo run --locked -p rui-tint`，在[色笺](examples/tint/)里切换配色、复制色值或导出 CSS 变量。

**创建你自己的客户端**，在源码根目录执行下面的命令，目标目录必须不存在：

```sh
cargo run --locked -p cargo-rui --features local-source -- new ../my-app
cd ../my-app
cargo run
```

新窗口是临时清单：回车或点击添加，用复选框、支持半选的「全选」和「清除已完成」整理事项。它展示受控输入、列表业务键、主题切换和按钮状态，最多 100 项，关窗不保存。需要持久化时请看下方的片段库。

修改新应用里的 `src/App.rui`，保存后在应用目录再次运行 `cargo run`。起点是[可独立编译的模板](examples/starter/src/App.rui)，已配好 `rui`、`rui-kit` 和 `rui-build`。项目名使用英文字母开头，之后可用字母、数字、短横线或下划线。父目录需要存在，可含空格。请避开 Rui 内部包名，并选择未被上层工作区 `members` 覆盖的路径，例如 Rui 仓库的同级目录。生成器对常规成员模式做保守检查，匹配时即使设了 `exclude` 也会拒绝；不会完整模拟 Cargo 的工作区解析。生成器不会修改上层 Cargo 清单或初始化 Git；新项目以绝对路径引用当前源码，移动 Rui 后需相应更新依赖路径。首次运行会调整随附锁文件，之后可加 `--locked`。

**从其他目录创建项目**：在 Rui 根目录执行一次 `cargo install --locked --path crates/cargo-rui --features local-source`，确保 Cargo 的可执行文件目录在 PATH 中。然后在你存放项目的目录执行：

```sh
cargo rui new my-app
cd my-app
cargo run
```

上述本地开发版 CLI 会[自动寻找 Rui 源码](docs/tooling.md#新建项目)。发布版 CLI 自带模板，直接写入与 CLI 同版的 Git Tag，不依赖本地源码；对应版本发布后才能从 GitHub 构建。见[版本发布流程](docs/release-process.md)。已有应用请看下方手动接入说明。

## 设置应用图标与打包

把正方形 PNG 放到应用的 `resources/app-icon.png`，在应用包根目录的 [Rui.toml](examples/workbench/Rui.toml) 里配置。新项目已生成此文件，直接修改即可。版本号沿用 `Cargo.toml` 的包版本：

```toml
[app]
name = "我的应用"
identifier = "com.example.my-app"

[bundle]
icon = "resources/app-icon.png"
```

macOS 在应用目录运行 `cargo rui bundle` 生成本地签名的 `.app`。Windows 本机构建用 `cargo build --release`，构建助手把图标和版本信息嵌入 EXE。无需手做 ICNS 或 ICO。Windows 和 Linux 还可以用 `cargo rui bundle` 生成[本机便携包](docs/tooling.md#Windows-与-Linux-便携包)，不含系统库和安装器。估算交付体积请看 Release 产物，不用 `target/debug`。见[打包与平台限制](docs/tooling.md#发布构建与-macos-应用包)。

[Kit 内置图标](docs/kit.md#内置图标)可直接写 `<Icon name="rui:search" />`。应用自有图片和 SVG 放在 `src/assets/`，与程序图标分开。头像等[运行时外部图片](docs/components.md#运行时加载外部图片)可用 `rui::Image::from_file` 加载，替换无需重新打包。[工作台入口](examples/workbench/src/main.rs)演示独立托盘图标、应用动作和 macOS 原生菜单。托盘支持 macOS、Windows 和[可选的 Linux 后端](docs/windows.md#windows-和-linux-托盘)。关闭转隐藏、常驻、[系统通知](docs/windows.md#系统通知)、[全局快捷键](docs/windows.md#全局快捷键)和[登录启动](docs/windows.md#登录时启动)均需显式启用。

## 运行持久化客户端

```sh
cargo run --locked -p rui-notes -- "$HOME/rui-notes.json"
```

[片段库](examples/notes/src/Notes.rui) 演示根参数注入、按业务键隔离编辑器状态、搜索、后台保存和未保存关窗保护。新建片段、填写标题与多行内容，点「保存」，关闭后再执行同一命令即可读取。请使用专用文件；示例按单写者设计，详见[持久化与验收](docs/prototype.md#片段库)。应用使用可选的 [rui-kit](crates/rui-kit/)，不需要在自己的构建脚本里注册库内部的样式。

## 在自己的 Cargo 项目中使用

使用 Rust 1.100.0、Cargo 和目标平台的原生构建工具。以下假定 `rui` 仓库与新建的 `my-app` 是同级目录。两个包未发布到公共注册表，**不要用 crates.io 上的同名包替代**。

```sh
cargo new my-app
cd my-app
```

在应用的 `Cargo.toml` 中修改已有的依赖区，并添加构建依赖：

```toml
[dependencies]
rui = { path = "../rui/crates/rui" }

[build-dependencies]
rui-build = { path = "../rui/crates/rui-build" }
```

手工接入时在应用根目录添加 `build.rs`。`cargo rui new` 已自动生成；添加组件、使用内置样式、剪贴板和图片资源不用改它。[为什么保留构建脚本？](docs/build-probe.md)

```rust
fn main() -> std::io::Result<()> {
    rui_build::build()
}
```

在 `src/Counter.rui` 中声明组件。把 Rust 模块项直接写在顶层，再写一个与文件同名、以大写字母开头的组件函数。函数签名固定为 `fn Counter() -> View`，不加属性或修饰符。用 `let` 准备本次渲染的数据，最后用 `return (...);` 返回一个根元素：

```jsx
#[derive(Default)]
struct State {
    count: u32,
}

impl State {
    fn increment(&mut self) {
        self.count += 1;
    }
}

fn Counter() -> View {
    let caption = format!("点击了 {} 次", state.count);
    return (
        <button label="增加计数" class="flex items-center justify-center rounded-lg h-10 px-4 bg-[#6244db] text-[#ffffff]" onClick={State::increment}>
            {caption}
        </button>
    );
}
```

`State` 保存跨帧计数，`caption` 每次渲染重新计算。无状态组件可以省略 `State`。普通字段无需 getter；复杂页面可以[比较视图输入、复用计算结果和重组件](docs/components.md#投影视图与重组件复用)。`View` 是 `.rui` 语法的一部分，不需要导入。编译器仍生成 `Counter::render`，在 `src/main.rs` 中用它启动窗口：

```rust
rui::components!();

fn main() -> std::io::Result<()> {
    rui::run!(rui::Window::new("Counter").size(320., 180.), Counter::render)
}
```

新应用推荐沿用源码包的依赖基线。仅当新项目还没有锁文件时，从应用目录执行：

```sh
test -f Cargo.lock || cp ../rui/Cargo.lock .
cargo check
cargo run --locked
```

首次检查会将锁文件调整为应用自己的依赖图，之后保留并提交应用自己的锁文件。已有项目不要覆盖锁文件。路径依赖需要保留整个 Rui 工作区；离线构建还需要本机已有相应的依赖缓存。

修改组件后重新构建。若将该组件在父模板中写成两个 `<Counter />`，它们各自持有状态，父视图重绘不会重置计数。

## 编辑和即时预览

安装 CLI 后，在应用目录运行 `cargo rui dev` 持续检查构建；预览用 `cargo rui dev --live`，重启模式用 `cargo rui dev --restart`。默认只读当前目录的 Cargo.toml。也可从 Rui 根目录预览上面创建的应用，先退出前一个窗口：

```sh
cargo run --locked -p cargo-rui -- dev --manifest-path ../my-app/Cargo.toml --live
```

添加一条清单项，再修改模板里的「临时清单」静态文本或核心标签上的静态内置工具类，观察状态是否保留。`--live` 只热更新这两类内容。修改 `.rui` 返回模板括号外的 Rust 逻辑（例如组件函数里的 `let`）会停止旧预览并提示重建；重新执行上面的命令即可。修改模板结构、模板内表达式或外部 `.rs` 文件则保留最后一次有效预览，需退出并重建才能应用。另有只构建模式和显式 `--restart` 模式。见[开发工具](docs/tooling.md)和[VS Code 高亮与语言服务](editors/vscode/README.md)。

## 在原始组件中定位 Rust 错误

可选的 Cargo 子命令不需要添加到应用依赖。在 Rui 仓库根目录安装一次，然后回到应用目录执行检查：

```sh
cargo install --path crates/cargo-rui --locked --features local-source
cd ../my-app
cargo rui check --all-targets
```

`cargo rui check` 会在 rustc 原始诊断前附上可定位的 `.rui` 路径、行、列和源码。例如传错 Props 类型时，可以直接跳到模板中对应的 `false`，不用查找 `OUT_DIR`。解析与绑定阶段的错误仍由普通 Cargo 构建直接报告。该命令不接管 `rustc`，也不会改变编辑器设置。详见[映射边界](docs/architecture.md#rust-源码诊断)。

## 框架边界

| 包 | 职责 |
| --- | --- |
| [rui](crates/rui/) | 应用运行时：窗口、实例、事件、输入、任务和 GPUI 控件适配。 |
| [rui-build](crates/rui-build/) | Cargo 构建入口：发现组件、诊断位置、输出模块。 |
| [rui-kit](docs/kit.md) | 可选组件库：表单、动作、导航、布局与状态反馈。 |
| [rui-syntax](crates/rui-syntax/) | 单文件组件语法、Rust 表达式和模板树，不依赖控件表。 |
| [rui-compiler](crates/rui-compiler/) | 校验元素契约、绑定事件和样式，生成统一的组件调用。 |
| [rui-contract](crates/rui-contract/) | 内置控件的共享声明，不依赖编译器或 GPUI。 |
| [rui-style](crates/rui-style/) | 静态和动态工具类共享的数值、单位与类型化声明。 |
| [rui-sourcemap](crates/rui-sourcemap/) | 构建期和诊断工具共享的位置映射及有效性检查。 |
| [cargo-rui](crates/cargo-rui/) | 可选的 Cargo 子命令，创建项目、检查、格式化、语言服务与开发预览。 |

最小应用只接入前两个包。构建链不依赖 GPUI。组件作者可以在模板中使用条件、带键循环、受控输入和异步任务；控件库作者可以[注册新标签、事件和原生样式](docs/architecture.md)，无需改解析器或 Rust 生成器。核心按钮不规定居中、尺寸和颜色。

[消费者测试](tests/consumer/) 使用 GPUI 测试窗口驱动点击和键盘输入，覆盖重排后焦点、取消请求和卸载等场景。运行 `cargo test --workspace --locked` 验证框架；只测构建链可用 `cargo test --locked -p rui-syntax -p rui-compiler -p rui-style -p rui-build`。

**当前边界**：API 未稳定。虚拟列表仅支持等高行；语言服务不替代 Rust 类型检查，源码映射只报告有把握的位置。完整无障碍、系统输入法和跨平台行为仍需实机验收。早期 `.rsx` 已迁移到 `.rui`，不再维护双入口。
