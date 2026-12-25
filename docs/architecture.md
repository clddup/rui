# Rui 的编译边界与扩展协议

[接入](../README.md) · [组件语法](components.md) · [验证](prototype.md) · [渲染后端选择与表格实测](render-backend.md)

普通应用依赖 `rui`，其 Cargo 构建脚本依赖 `rui-build`。编译器既不打开窗口，也不生成 `gpui::div()` 等控件构造代码。GPUI 是当前唯一后端；划分编译边界不代表已有多后端支持。

仓库内的框架包、示例、测试和工具统一从[根清单](../Cargo.toml)的 `[workspace.dependencies]` 继承依赖。新增依赖时只在根声明版本或路径，在成员包中用 `rui.workspace = true` 等声明实际用途。平台条件、可选依赖和测试功能留在使用方，不向其他成员开启。

`cargo rui new` 生成的应用自成工作区，不继承仓库的依赖表。发布版 CLI 固定 Git Tag 和精确版本，本地开发版及完整 SDK 使用源码绝对路径。工作区外的示例验收会把依赖表复制到临时工作区并调整路径，由 Cargo 解析继承。

## 一个函数组件如何成为 Rust

| 阶段 | 输入和输出 | 责任 |
| --- | --- | --- |
| [语法](../crates/rui-syntax/src/) | 源文 → `Component` 语法树 | 分别保存顶层 Rust 模块项、组件函数的渲染语句和 `return (...);` 中的根元素。`syn` 解析 Rust 项、语句和表达式。模板层描述标签、属性、对象、文本、条件和带键循环。此时 `style` 和任意对象属性语法相同。 |
| [绑定](../crates/rui-compiler/src/bind.rs) | 语法树 + [注册表](../crates/rui-compiler/src/schema.rs) → [IR](../crates/rui-compiler/src/ir.rs) | 解析模块路径，规范化字段，检查重复、缺失、子内容及插槽；区分值、文本、回调、样式和子节点，分配调用站点。 |
| [生成](../crates/rui-compiler/src/emit.rs) | IR → `syn::File` | 生成 `render` 入口，先绑定 `props` 和可选的 `state`，再执行局部语句、构造模板。每个元素先在声明方构造 `Props`，再用站点和 `render` 进入子作用域。条件与循环保留 Rust 表达式，不解释业务逻辑。 |
| [Cargo](../crates/rui-build/src/lib.rs) | 组件目录 → `OUT_DIR/rui` | 递归发现文件、检查模块名及组件函数名与文件名是否一致、输出模块索引和格式化后的 Rust，给前端错误加文件路径与行列。 |
| [运行时](../crates/rui/src/runtime.rs) | 编译后的 `render` → GPUI 元素 | 管理组件实例和事件所有者；具体布局和交互由[控件](../crates/rui/src/elements.rs)与[样式适配器](../crates/rui/src/style.rs)完成。 |

工具可以单独调用 `Compiler::analyze(source)` 获取 IR，或调用 `Compiler::compile(source)` 获取 Rust。前者不运行 rustc，因此不能验证跨模块类型、借用或可见性。语法树基于 Rust token 和 span，不是保留全部空白和注释、支持错误恢复的编辑器语法树。

0.4 开发版 IR 迁移：`ir::Component.retained_height` 由 `Option<u32>` 改为 `Option<ir::RetainedHeight>`。直接读写 IR 的工具要区分 `Pixels(u32)` 和 `Prop(syn::Ident)`；只检查是否声明保留区域仍可用 `.is_some()`。后者的字段存在性由模板编译器检查，类型由 rustc 核对。原有固定高度模板不需要修改。

同一开发版中，`ir::Call` 新增 `content_order`。手写 IR 的工具可用 `Call::new(tag, target, imported, site, fields)` 构造按字段求值的调用，或给结构体字面量补 `content_order: Vec::new()`；解构时读取新字段或用 `..`。每个字段仍只出现一次，`Field::children()` 返回该字段的全部内容。默认内容和命名填充交错时，按 `ContentSegment` 顺序求值：`field` 是包含显式属性的字段表下标，`nodes` 是字段内半开区间。例如 `<Card>A<fill name="side">B</fill>C</Card>` 对应 `(0, 0..1)、(1, 0..1)、(0, 1..2)`。改写字段或节点时须同步更新片段，逐字段无重叠、无缺口地覆盖全部子节点（空填充用一次 `0..0`）；空表表示直接按字段顺序求值。站点按源码顺序重新分配，升级后重新构建并重启 Live，不跨版本复用实例。应用和第三方 Props 不需要增加字段。

## 批量构建与写入

`rui-build` 先按目录排序发现组件，再为所有文件准备生成内容。语法或语义绑定出错时，按发现顺序汇总各文件的首个错误，不写入本轮产物。目录、模块名冲突和读取失败可提前退出。全部准备完成后才逐个比较内容，跳过相同文件，最后更新模块索引。只移动源码行号时，可以只更新映射而不改生成的 Rust。移除组件只从索引取消引用，不清空整个构建目录。

默认 `build()` 还支持[逐组件编译缓存](../crates/rui-build/src/cache.rs)。至少有两个模板且总大小达到 16 KiB，或有至少 64 个模板时才尝试使用，避免小工程为校验构建脚本付出比编译更高的代价。文件大小只决定是否尝试，不用于判断命中。`build_with` 的自定义词表可能在执行期间改变，始终全量编译并跳过相同文件的写入。

- 每次仍重新发现模块、拒绝大小写折叠后冲突的输出路径、校验 SVG 和位图，并重建模块索引及必要的共享动态样式表。live 即使命中也写出本次会话的完整源码快照。
- `OUT_DIR/rui/components.v1.json` 只保存摘要及动态样式标志。输入包括构建脚本可执行文件的实际内容（含静态链接的编译器、契约和工具类）、源码目录及其绝对位置、相对模块路径、live 模式、资源键和模板原文。Rust、映射与动态标志必须一起通过校验，才跳过该组件的解析和生成。缓存不提供文件路径，损坏或缺失时重编；它不是针对恶意构建目录的信任边界。
- 改动的组件仍整文件编译，不做函数内增量解析。缓存只在 Cargo 实际调用构建脚本时工作，不改变 Cargo 的文件监听。编译失败不发布；磁盘写入或快照写入失败不保证整批回滚。见[流水线回归](../crates/rui-build/src/pipeline_tests.rs)和[实测](performance.md)。

## 应用配置和原生桌面

[应用配置](../crates/rui-contract/src/manifest.rs)由 `rui-contract/manifest` 提供，只在 CLI 和构建助手中启用。`rui-build` 通过 Cargo 的编译期环境传递应用名称与标识符，打包覆盖仅对所选包生效；[系统通知](windows.md#系统通知)显式启用才注册平台身份。应用包的 `Rui.toml` 提供名称、标识符和 PNG 路径，Cargo 提供版本；同一份路径及尺寸约束先于平台解码。macOS CLI 在临时目录生成 ICNS 并签名后发布，Windows 本机构建把 ICO 和版本资源写入 EXE。`rui` 运行时不为此解析 TOML，组件图片和 SVG 的编译协议也不依赖打包平台。

[菜单描述](../crates/rui/src/window/menu.rs)区分焦点命令、应用动作和内置生命周期操作。应用菜单和 Dock 启动时交给 GPUI，禁用项不绑定业务处理器。托盘由平台后端持有，每次替换先准备图标、菜单和回调目标，成功后才换入；旧菜单的排队动作随原目标失效。应用动作通过 `Desktop` 请求开窗或退出，与窗口事件共用开窗计数和关闭保护，不要求应用依赖 GPUI 或 AppKit。见[窗口策略](windows.md#macos-状态栏系统托盘)。

Windows 托盘用专属顶层窗口接收 Explorer 广播，原生菜单循环不借用 GPUI；应用线程只接收有代次的动作，按实际隐藏记录恢复存活窗口。Linux 的可选 `linux-tray` 使用 ksni 与 zbus，分开跟踪监听器、宿主和注册状态，路由变化时更换总线实例。Wayland 不冒充支持隐藏。全局快捷键独立于托盘和焦点命令，沿 GPUI 的按键语法显式请求；请求随组件释放而取消，成功后由句柄管理。登录启动须先核对实际安装身份，不能只相信清单，也不属于构建或启动的隐式副作用。

## Rust 源码诊断

生成器为状态类型、组件函数内的局部语句、标签、字段、事件和表达式保留来源。构建脚本在每份生成的 `.rs` 旁写入 `.rs.map`。它仅在同一 Rust 模块项、同一层分隔符内对齐格式化前后的 token，允许格式化器增加尾逗号。注册表路径来自另一份源码，不能直接当作模板位置。无法确定对应关系的子树不做猜测。

[映射格式与读取](../crates/rui-sourcemap/src/lib.rs) 使用 UTF-8 字节半开区间。原始区间可重复或不按源码顺序出现；查找按生成文件中的位置进行。读取时校验版本、源文件和生成文件内容指纹、区间边界及顺序。映射包含本地绝对路径，只是本次构建的辅助文件，不要随应用分发。

[Cargo 子命令](../crates/cargo-rui/src/main.rs) 调用 `cargo check --message-format=json`，处理主次位置、宏展开和子诊断；查到位置时输出从 1 开始的行和 Unicode 字符列。它保留 rustc 原始诊断、Cargo 标准错误和退出码。可转发 `--workspace`、`--manifest-path`、`--target-dir` 等检查参数，`--message-format` 由子命令管理。缺失、损坏、过期、无法对齐的映射及未映射的生成代码只显示原始诊断。普通 `cargo check` 与 rust-analyzer 的行为不变，这不是 LSP。

## 独立组件库

### 直接使用视觉组件

[rui-kit](../crates/rui-kit/) 是可选的独立 Rust 包，不是 GPUI Kit，也不是编译器内置词表。在应用普通依赖区加 `rui-kit = { path = "../rui/crates/rui-kit" }`，在 `.rui` 文件顶层写 `use rui_kit::{Button, Panel, TextField, Variant};` 即可。应用仍使用普通的 `rui_build::build()`。

[组件索引与使用规范](kit.md) 列出每个组件的参数、事件、键盘规则和源文件。模板按目录生成到私有模块中，与原生组件一起由[公共入口](../crates/rui-kit/src/lib.rs)显式导出。应用只依赖根导出，不需要了解内部的文件组织。共用颜色、尺寸、焦点样式由[主题](../crates/rui-kit/src/theme.rs)提供，各组件负责变体与完整外观。核心 `button` 提供默认交互反馈，不预设尺寸、排列或内容布局。

[设置页消费方](../tests/consumer/src/Preferences.rui) 同时使用多个受控控件。[跨层交互测试](../tests/consumer/src/kit.rs) 通过 `rui::native::{Root, init}` 和 GPUI 的 `test-support` 验证键盘、重排和禁用行为。`Root::mount_with` 和应用使用同一条根渲染路径。

### 组件作者模型

实现与边界以[核心能力清单](core-capabilities.md)和[逐项验收](core-validation.md)为准。

目标：组件库作者和应用作者用同一种 `.rui` 写法。判断标准不是应用能否写一个大写标签，而是**库作者能否只用公开接口实现有交互、可换外观、能被别的库组合的组件**。不引入第二套渲染器，编译器不根据组件名分派行为。

| 层 | 负责 | 不负责 |
| --- | --- | --- |
| 应用 | 持有业务值、接受或拒绝变更、传入模板片段 | 追踪编辑器实体、手工刷新列表 |
| `.rui` 组件库 | Props、默认值、结构、文字、主题、事件映射、内容插槽 | 在渲染中安装监听或持有窗口 |
| `rui::primitives` | 可复用交互、输入法保护、坐标、焦点、弹层、可访问性语义和生命周期 | Kit 颜色、图标、业务选项 |
| 专用适配器 | 经测量需要的虚拟化、编辑、平台绘制等 | 用私有入口阻止第三方复用 |

实现和验收路径：

1. **事件与组合。** `Callback` 变换保留原接收者，`Part<T>` 由接收组件按需挂载。用[第三方组件库](../tests/widget-lib/src/ChoiceList.rui)消费[应用传入的行模板](../tests/consumer/src/TagRow.rui)，再由[应用](../tests/consumer/src/TagFilter.rui)决定是否选中。验证禁用、连续选择、取消与实际绘制；两边模板都不导入 GPUI。
2. **交互与生命周期。** 先提供通用原语，再把 SearchField、Slider、Select、Dialog、Drawer、Popover 的外观还给模板。用[测试模板](../tests/core/src/Instrument.rui)验证键盘、拖动、布局和挂载清理，另测编辑器句柄换绑、禁用及焦点。Separator、ColorPicker 只需要组合。
3. **通用视口。** Table 组合 DataGrid 的单选、列宽、表头片段和事件，Tree 组合 VirtualList::Projected 的惰性行。树投影和排序策略留在 Kit；核心只提供片段、挂载和更新。完整用法见[数据视口](data.md)。
4. **工具和交付。** 检查固定版本项目的补全、源码归档和应用回归。`cargo test --locked --workspace --features rui-consumer-tests/binding-probe` 覆盖上述路径；`cargo clippy --locked --workspace --all-targets --features rui-consumer-tests/binding-probe -- -D warnings` 检查示例和库。测试窗口不是实机读屏或物理跨屏测试。

新增组件从[组合接口](components.md#组件库的可复用行为)开始；只有多个模板都缺少同一类能力时才扩展通用原语。图表和视频不进入此次迁移，也不列为 Kit 依赖。

### 自己封装库

**只发布组合组件时**，库和应用分别依赖 `rui` 和构建期的 `rui-build`。库自行编译模板、调用 `rui::components!()`，公开导出组件模块即可。应用在 `.rui` 文件顶层写 `use widget_lib::StepButton;`，在组件函数返回的模板中写 `<StepButton step={2} onStep={State::change}>Add</StepButton>`。无需在应用里复制模板、引入 GPUI 或注册库内部使用的私有标签。见[组件模板](../tests/widget-lib/src/StepButton.rui)及[库入口](../tests/widget-lib/src/lib.rs)。

**带默认值的组件**：模板库在[属性声明](components.md#组件属性默认值)里标记字段即可。未注册大写调用同时导入 `Props` 类型和可选的同名构造宏；没有宏则回退到结构体字面量。两条路径都按声明方的属性顺序求值一次。带默认值的模块使用 `typed-builder` 派生，在编译期检查必填项，不需要运行期字段表，也无需应用再添加依赖。原生库可通过 `rui::native::typed_builder` 派生并将 `rui::native::builder_props` 与类型一起重导出为 `Props`，见[三态控件声明](../crates/rui-kit/src/forms/Checkbox.rui)和[开关](../crates/rui-kit/src/forms/Switch.rui)。普通手写模块仍只需类型和 `render`。

函数组件也可封装自身状态并向父组件[派发有类型的自定义事件](components.md#向父组件发送自定义事件)。只有需要原生绘制或上下文时才需使用原生扩展。

**要让应用也能直接写小写原生标签**，可将契约做成无依赖的[独立声明包](../tests/widget-contract/src/lib.rs)。库在普通依赖中引入声明包，应用只在构建依赖中引入声明包，原生库仍为应用的普通依赖。内置控件使用[同一机制](../crates/rui-contract/src/lib.rs)：

1. 契约宏列出模块、标签别名、字段及类型。运行时执行 `widget_contract::controls!(rui::native::define_controls);`，生成各模块的 `Props` 和转发入口，调用外层同名渲染函数。载荷类型只在目标库解析。
2. 构建时将同一份声明投影为注册表。库内部用前缀 `"crate"`，应用用 `"::widget_lib"`（如重命名依赖则用别名）。批量注册任一标签冲突或非法时，整批不生效。对照[库构建脚本](../tests/widget-lib/build.rs)和[消费方](../tests/consumer/build.rs)。

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut compiler = rui_build::Compiler::default();
    compiler.register_all(widget_contract::controls!(rui_build::control_specs, "::widget_lib"))?;
    compiler.utility("step-frame", "::widget_lib::FRAME")?;
    compiler.class("field-frame", "w-[200px] h-[40px]")?;
    rui_build::build_with(&compiler)?;
    Ok(())
}
```

对于已有手写 Props 或普通模板，也可用 `Compiler::register` 和 `ElementSpec` 手动描述。[编辑器模板](../tests/consumer/src/widgets/Editor.rui)示范了这种做法。`Compiler::default()` 加载内置标签，`Compiler::empty()` 从空表开始。`script`、`slot` 和 `fill` 是保留名。路径应优先使用 `crate::` 或外部包绝对路径。

| 共享声明 / 手动注册 | 目标 `Props` 字段 |
| --- | --- |
| `step: required(i32)` 或 `step: optional(i32)` → `required("step")` / `optional("step")` | Rust 值 `T` / `Option<T>`；可选项未提供时为 `None`。 |
| `value: text` 或 `value: optional_text` → `text("value", true)` | 转为拥有所有权的 `String`。第二个参数为 `false` 时字段为 `Option<String>`。 |
| `on_step: event(i32)` 或 `on_step: optional_event(i32)` → `event("on_step", true)` | `rui::Callback<T>`；`false` 表示 `Option<rui::Callback<T>>`。`onStep` 与 `on_step` 映射到同一字段，不可重复传入。 |
| `style: styles` → `styled()` | `style: rui::Styles`，接收 `class` 与 `style` 合成的有序计划。 |
| `children: children` → `children()` | `children: rui::Children`；即使无内容也会传空集合。 |

注册只描述契约，不会替代 Rust 类型检查。控件实现 `pub fn render(scope: &mut Scope<'_>, props: Props) -> View`，其中 `Scope`、`View` 和匹配版本的 `gpui` 从 `rui::native` 导入。`Scope` 仅在本次渲染借用，不能保存到事件闭包；交互节点通过 `scope.click_id(局部编号)` 获得独立身份。`props.style.apply(div())` 仅应用静态样式；要支持[动画和位移](motion.md)，用 `let (node, presentation) = props.style.apply_in(scope, 0, div());`，在挂接交互和子节点后返回 `presentation.wrap(node)`。`props.children` 按值迭代一次。事件闭包在 UI 线程调用 `props.on_step.emit(value, cx)`，更新声明方并触发重绘。普通应用组件不需要使用此原生接口。

原生控件用 `scope.native_state(site, init)` 创建与当前组件路径和局部站点绑定的 GPUI 实体；同一控件内不同实体应使用不同的固定编号。连续渲染复用，卸载后释放，不可跨帧保留 Scope。需要直接访问窗口与 App 时用 `scope.with_context` 临时借用。不要在渲染中同步向正在渲染的所有者派发事件，以免重入。

[组合输入](../crates/rui/src/input.rs)可用 `scope.single_line_editor(site, props, on_blur)`，将返回的完整视图挂载一次，不要再单独挂载编辑器实体。返回的可选句柄仅供原生适配器配置输入、选择和焦点；禁用时仍同步状态，但只返回不可编辑的视图和 `None`。输入法预编辑、外部值待同步或不可编辑时不派发提交型失焦回调。示例：[数字输入](../crates/rui-kit/src/forms/NumberInput.rui)把字符串草稿和已接受数值分开。

原生作者需要在事件中访问 App 时，可用 `rui::native::callback` 创建接收载荷与 `&mut App` 的回调。它不绑定组件所有者，也不自动通知重绘。捕获实体的弱引用，触发时尝试更新，更新成功后按需 `notify`；不要形成实体与回调间的强引用环。普通业务仍用 `State::方法` 和 `Callback::send`。

## 样式注册与生成

[集成测试](../tests/consumer/src/Extensions.rui) 同时使用了两种扩展：

- `class` 将现有基础规则组合为有名字的声明序列，不允许递归引用别名。
- `utility` 注册一个新的、无捕获的 `fn(Div) -> Div`。例如 `step-frame` 通过原生 `Styled` 调用组合裁剪和尺寸。只需组合已有工具类时优先用 `class` 别名，保留按钮的内置状态处理。函数路径必须以 `crate::` 或 `::` 开头，签名由 rustc 校验。它扩展的是精确工具类名，不是新增 CSS 语法或任意内联值类型。

两者共享名称空间，不能覆盖内置类或重复注册。静态字符串在构建时转成有序声明与函数路径；内联属性名仅在绑定时解析为数值键 `InlineProperty` 或颜色键 `InlineColor`。颜色走独立的 `u32` 通道，不经过浮点像素转换；运行时检查数值范围并应用。一个 Cargo 包中只要有动态 class，就在 `components!()` 的调用位置生成一张有序的 `__RUI_UTILITIES` 表（保留该值名）。不同包的同名样式相互隔离。纯静态包无表；独立 `Compiler::compile` 则生成自包含代码。运行时按模板顺序应用，不按表顺序应用；例如 `w-[10px] step-frame w-[100px]` 的最终宽度由最后一项决定。没有启动时全局注册，也不把原生控件库链接进构建脚本。

### 样式如何交给 GPUI

`gpui::Styled` 是 Rust 样式设置接口，不解析 class。`rui-style` 负责解析、校验工具类，维护[唯一的声明到方法映射](../crates/rui-style/src/setters.rs)。[静态代码生成器](../crates/rui-compiler/src/emit/styled.rs)和[运行时适配器](../crates/rui/src/style.rs)从这份映射分别生成直接调用和动态匹配。两者都借用当前节点的 `StyleRefinement` 就地修改，不搬动整个 `Div`。只有应用侧链接 GPUI，构建脚本不需要它。

完全静态的 class（含数组和别名）在编译时形成常量切片。每段连续的普通声明合成一个无捕获函数，直接调用全限定的 `Styled` 方法，不逐条匹配枚举。遇到状态、动画或原生 utility 就结束当前段，保留声明顺序。原生 utility 仍可修改整个 `Div` 并接管按钮交互；编译器生成的样式函数不会接管交互。

重绘时 [Styles](../crates/rui/src/styles.rs) 直接借用常量切片，追加规则时才复制。含动态 class 或内联表达式的计划仍按顺序构造，保留动态诊断位置，内联最后应用。两条路径共用同一套按钮状态、动画和样式解析逻辑。

GPUI 的方法名不自动成为工具类。未内置的能力可在原生控件中直接调用，或像 [第三方示例](../tests/widget-lib/src/lib.rs) 那样注册具名 utility。不要按方法数量估算支持范围：单个参数化设置就能覆盖许多预设，而负值、分数和单位仍受 Rui 的规则约束。

## 身份与更新

每个调用站点属于声明它的模板。嵌套调用继承父路径，循环另加循环站点和带字节长度的业务键。站点只保证在同一编译产物内稳定，不可当持久化 ID。状态属于连续挂载的实例；Props、插槽和输入回调每次渲染重新计算。插槽内容在进入接收方之前构造，因此其点击仍更新声明方。

[Scope](../crates/rui/src/runtime.rs) 在一次根渲染内复用路径字符串：进入子组件或循环行时追加后缀，返回或异常展开时截断。需要跨越构造阶段的标识各自持有副本，不借用这个临时缓冲区。同步事件和有效的异步结果统一由 [Instance::dispatch](../crates/rui/src/task.rs) 更新状态、启动后续任务。普通路径默认通知实例；显式返回 `Update::Unchanged` 跳过本次通知，不保证永久隐藏后续完整渲染可读取的值。

[投影](reactivity-design.md)是可选的实例提交策略，比较模板完整本地输入，而非推断任意 Rust 的读写。它不与自动文字绑定叠加。父组件仍要构建时，[显式保留的子组件](components.md#投影视图与重组件复用)可独立拥有 GPUI 视图和 Store 订阅；只有输入等价且外部尺寸已确定时才尝试复用。两者可组合，也可独立使用。

[自动文字绑定](components.md#自动局部文字更新)改变通知目标，不拦截任意 Rust 赋值。[编译器](../crates/rui-compiler/src/emit/plan.rs)先检查整个组件，失败即沿用普通路径。[实例缓存](../crates/rui/src/bindings.rs)只保存当前读取的字段快照，提交时比较这些输入，重算受影响的表达式并替换实际依赖，即使输出相同。相同表达式共享计算，不共享视图身份。只有显示字符串改变才通知对应的 GPUI 文字实体；辅助功能开启时不使用 GPUI 绘制缓存。缓存随组件实例释放，不建立全局订阅表。

`onInput={State::edit(id)}` 的 `id` 在生成视图时取得快照，输入控件再把 `String` 作为最后一个实参传入。是否有事件载荷取决于 Rust 方法签名，不取决于事件名字。模板绑定的 `Callback` 只持有声明方的弱实体引用；手工创建的 `Callback::new` 持有自己的闭包，不与实例生命周期绑定。任务按实例和任务名隔离，通过代次和弱引用阻止被替换或卸载的请求更新当前状态。详见[事件和任务回归](../tests/consumer/src/interaction.rs)。

### 共享状态如何通知视图

[Store](../crates/rui/src/store.rs) 在同步根构建期间收集选择器，不需要编译器扫描外部 Rust 实现。每次构建先在锁内登记并取同一来源的不可变快照，投影、比较、唤醒和旧值析构在锁外。嵌套根有独立的收集范围，异常展开恢复外层；成功构建后替换依赖。未读取 Store 的根不启动任务。已订阅的每个根共享一个容量为 1 的唤醒通道；工作线程不接触 GPUI，前台任务在投影值变化时通知当前根，帧合并交给 GPUI。窗口从不可见变为可见时重新核对，关闭时释放订阅与任务。此机制不保证多个 Store 之间的事务一致性。

原生组件作者可用 `Scope::retained(site, layout, init, sync)`：每帧同步最新输入，`sync` 返回绘制输入是否已变。变化时直接用新内容参与当前帧，未变化时走 GPUI 缓存。外部尺寸必须可由布局直接确定，非缓存路径须保持相同尺寸。主题与 Store 在同步构建中读取并传给原生视图，延迟构建不继承模板上下文。回调不可作为旧闭包直接留在缓存内：参考 [Tree](../crates/rui-kit/src/data/tree.rs) 和 [Viewport](../crates/rui-kit/src/data/viewport.rs)，通过弱引用取当前的处理器。不能证明这些条件的组件保持普通渲染。

### 哪些工作交给 gpui-base

- **交互和动画**：复用输入编辑器、焦点管理、浮层、表格语义及 [motion](../crates/rui/src/motion.rs) 的过渡、弹簧、关键帧和出入场采样。Rui 负责把模板状态映射为目标值和稳定的动画标识，不另起计时循环。
- **基础按钮**：Kit 可在布局合适的控件中使用 `gpui_base::Button`。核心 [button](../crates/rui/src/elements.rs) 保留 GPUI 的 `Div`，避免强加居中布局、行高或改变禁用子树的事件拦截顺序。普通悬停交给 GPUI；需要插值的悬停见[动画规则](motion.md)。
- **局部复用**：只有能列举完整绘制输入、且能让回调保持最新的子树才自动缓存。[表格和虚拟列表](data.md)用独立的 GPUI 视图和 `cached_unless_a11y`，无需业务组件添加容器。普通函数组件可能读取上下文、外部状态或插槽，不按调用站点或 Props 地址盲目跳过。复用视图不等于 GPU 只绘制变化的像素。
