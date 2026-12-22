# Rui 的编译边界与扩展协议

[接入](../README.md) · [组件语法](components.md) · [验证](prototype.md)

普通应用依赖 `rui`，其 Cargo 构建脚本依赖 `rui-build`。编译器既不打开窗口，也不生成 `gpui::div()` 等控件构造代码。GPUI 是当前唯一后端；划分编译边界不代表已有多后端支持。

## 一份模板如何成为 Rust

| 阶段 | 输入和输出 | 责任 |
| --- | --- | --- |
| [语法](../crates/rui-syntax/src/) | 源文 → `Component` 语法树 | `syn` 解析 Rust 模块项与表达式。模板层描述标签、属性、对象、文本、条件和带键循环。此时 `style` 和任意对象属性语法相同。 |
| [绑定](../crates/rui-compiler/src/bind.rs) | 语法树 + [注册表](../crates/rui-compiler/src/schema.rs) → [IR](../crates/rui-compiler/src/ir.rs) | 解析模块路径，规范化字段，检查重复、缺失、子内容及插槽；区分值、文本、回调、样式和子节点，分配调用站点。 |
| [生成](../crates/rui-compiler/src/emit.rs) | IR → `syn::File` | 每个元素先在声明方构造 `Props`，再用站点和 `render` 进入子作用域。条件与循环保留 Rust 表达式，不解释业务逻辑。 |
| [Cargo](../crates/rui-build/src/lib.rs) | 组件目录 → `OUT_DIR/rui` | 递归发现文件、检查模块名、输出模块索引和格式化后的 Rust，给前端错误加文件路径与行列。 |
| [运行时](../crates/rui/src/runtime.rs) | 编译后的 `render` → GPUI 元素 | 管理组件实例和事件所有者；具体布局和交互由[控件](../crates/rui/src/elements.rs)与[样式适配器](../crates/rui/src/style.rs)完成。 |

工具可以单独调用 `Compiler::analyze(source)` 获取 IR，或调用 `Compiler::compile(source)` 获取 Rust。前者不运行 rustc，因此不能验证跨模块类型、借用或可见性。语法树基于 Rust token 和 span，不是保留全部空白和注释、支持错误恢复的编辑器语法树。

## 批量构建与写入

`rui-build` 先按目录排序发现组件，再为所有文件准备生成内容。语法或语义绑定出错时，按发现顺序汇总各文件的首个错误，不写入本轮产物。目录、模块名冲突和读取失败可提前退出。全部准备完成后才逐个比较内容，跳过相同文件，最后更新模块索引。只移动源码行号时，可以只更新映射而不改生成的 Rust。移除组件只从索引取消引用，不清空整个构建目录。

这是增量写入，不是增量解析，也不保证磁盘写入失败时整批回滚。见[构建流水线回归](../crates/rui-build/src/pipeline_tests.rs)。

## Rust 源码诊断

生成器为状态类型、标签、字段、事件和表达式保留来源。构建脚本在每份生成的 `.rs` 旁写入 `.rs.map`。它仅在同一 Rust 模块项、同一层分隔符内对齐格式化前后的 token，允许格式化器增加尾逗号。注册表路径来自另一份源码，不能直接当作模板位置。无法确定对应关系的子树不做猜测。

[映射格式与读取](../crates/rui-sourcemap/src/lib.rs) 使用 UTF-8 字节半开区间。原始区间可重复或不按源码顺序出现；查找按生成文件中的位置进行。读取时校验版本、源文件和生成文件内容指纹、区间边界及顺序。映射包含本地绝对路径，只是本次构建的辅助文件，不要随应用分发。

[Cargo 子命令](../crates/cargo-rui/src/main.rs) 调用 `cargo check --message-format=json`，处理主次位置、宏展开和子诊断；查到位置时输出从 1 开始的行和 Unicode 字符列。它保留 rustc 原始诊断、Cargo 标准错误和退出码。可转发 `--workspace`、`--manifest-path`、`--target-dir` 等检查参数，`--message-format` 由子命令管理。缺失、损坏、过期、无法对齐的映射及未映射的生成代码只显示原始诊断。普通 `cargo check` 与 rust-analyzer 的行为不变，这不是 LSP。

## 独立组件库

### 直接使用视觉组件

[rui-kit](../crates/rui-kit/) 是可选的独立 Rust 包，不是 GPUI Kit，也不是编译器内置词表。在应用普通依赖区加 `rui-kit = { path = "../rui/crates/rui-kit" }`，脚本内 `use rui_kit::{Button, Panel, TextField, Variant};` 即可。应用仍使用普通的 `rui_build::build()`。

[组件索引与使用规范](kit.md) 列出每个组件的参数、事件、键盘规则和源文件。模板按目录生成到私有模块中，与原生组件一起由[公共入口](../crates/rui-kit/src/lib.rs)显式导出。应用只依赖根导出，不需要了解内部的文件组织。共用颜色、尺寸、焦点样式由[主题](../crates/rui-kit/src/theme.rs)提供，具体变体和交互由各组件实现，核心 `button` 不附带视觉策略。

[设置页消费方](../tests/consumer/src/Preferences.rui) 同时使用多个受控控件。[跨层交互测试](../tests/consumer/src/kit.rs) 通过 `rui::native::{Root, init}` 和 GPUI 的 `test-support` 验证键盘、重排和禁用行为。`Root::mount_with` 和应用使用同一条根渲染路径。

### 自己封装库

**只发布组合组件时**，库和应用分别依赖 `rui` 和构建期的 `rui-build`。库自行编译模板、调用 `rui::components!()`，公开导出组件模块即可。应用在脚本内 `use widget_lib::StepButton;`，直接写 `<StepButton step={2} onStep={State::change}>Add</StepButton>`。无需在应用里复制模板、引入 GPUI 或注册库内部使用的私有标签。见[组件模板](../tests/widget-lib/src/StepButton.rui)及[库入口](../tests/widget-lib/src/lib.rs)。

**带默认值的组件**：模板库在[属性声明](components.md#组件属性默认值)里标记字段即可。未注册大写调用同时导入 `Props` 类型和可选的同名构造宏；没有宏则回退到结构体字面量。两条路径都按声明方的属性顺序求值一次。带默认值的模块使用 `typed-builder` 派生，在编译期检查必填项，不需要运行期字段表，也无需应用再添加依赖。原生库可通过 `rui::native::typed_builder` 派生并将 `rui::native::builder_props` 与类型一起重导出为 `Props`，见[三态控件声明](../crates/rui-kit/src/forms/checkbox.rs)和[开关](../crates/rui-kit/src/forms/switch.rs)。普通手写模块仍只需类型和 `render`。

纯模板也可封装自身状态并向父组件[派发有类型的自定义事件](components.md#向父组件发送自定义事件)。只有需要原生绘制或上下文时才需使用原生扩展。

**要让应用也能直接写小写原生标签**，可将契约做成无依赖的[独立声明包](../tests/widget-contract/src/lib.rs)。库在普通依赖中引入声明包，应用只在构建依赖中引入声明包，原生库仍为应用的普通依赖。内置控件使用[同一机制](../crates/rui-contract/src/lib.rs)：

1. 契约宏列出模块、标签别名、字段及类型。运行时执行 `widget_contract::controls!(rui::native::define_controls);`，生成各模块的 `Props` 和转发入口，调用外层同名渲染函数。载荷类型只在目标库解析。
2. 构建时将同一份声明投影为注册表。库内部用前缀 `"crate"`，应用用 `"::widget_lib"`（如重命名依赖则用别名）。批量注册任一标签冲突或非法时，整批不生效。对照[库构建脚本](../tests/widget-lib/build.rs)和[消费方](../tests/consumer/build.rs)。

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut compiler = rui_build::Compiler::default();
    compiler.register_all(widget_contract::controls!(rui_build::control_specs, "::widget_lib"))?;
    compiler.utility("step-frame", "::widget_lib::frame")?;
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

注册只描述契约，不会替代 Rust 类型检查。控件实现 `pub fn render(scope: &mut Scope<'_>, props: Props) -> View`，其中 `Scope`、`View` 和匹配版本的 `gpui` 从 `rui::native` 导入。`Scope` 仅在本次渲染借用，不能保存到事件闭包；交互节点通过 `scope.click_id(局部编号)` 获得独立身份。`props.style.apply(div())` 应用样式，`props.children` 按值迭代一次。事件闭包在 UI 线程调用 `props.on_step.emit(value, cx)`，更新声明方并触发重绘。普通应用组件不需要使用此原生接口。

原生控件用 `scope.native_state(site, init)` 创建与当前组件路径和局部站点绑定的 GPUI 实体；同一控件内不同实体应使用不同的固定编号。连续渲染复用，卸载后释放，不可跨帧保留 Scope。需要直接访问窗口与 App 时用 `scope.with_context` 临时借用。不要在渲染中同步向正在渲染的所有者派发事件，以免重入。

## 样式注册与生成

[集成测试](../tests/consumer/src/Extensions.rui) 同时使用了两种扩展：

- `class` 将现有基础规则组合为有名字的声明序列，不允许递归引用别名。
- `utility` 注册一个新的、无捕获的 `fn(Div) -> Div`。例如 `step-frame` 实现了裁剪，即使编译器本身没有这一工具类。函数路径必须以 `crate::` 或 `::` 开头，签名由 rustc 校验。它扩展的是精确工具类名，不是新增 CSS 语法或任意内联值类型。

两者共享名称空间，不能覆盖内置类或重复注册。静态字符串在构建时转成有序声明与函数路径；内联属性名仅在绑定时解析为长度键 `InlineProperty` 或颜色键 `InlineColor`。颜色走独立的 `u32` 通道，不经过浮点像素转换；运行时检查数值范围并应用。一个 Cargo 包中只要有动态 class，就在 `components!()` 的调用位置生成一张有序的 `__RUI_UTILITIES` 表（保留该值名）。不同包的同名样式相互隔离。纯静态包无表；独立 `Compiler::compile` 则生成自包含代码。运行时按模板顺序应用，不按表顺序应用；例如 `w-[10px] step-frame w-[100px]` 的最终宽度由最后一项决定。没有启动时全局注册，也不把原生控件库链接进构建脚本。

## 身份与更新

每个调用站点属于声明它的模板。嵌套调用继承父路径，循环另加循环站点和带字节长度的业务键。站点只保证在同一编译产物内稳定，不可当持久化 ID。状态属于连续挂载的实例；Props、插槽和输入回调每次渲染重新计算。插槽内容在进入接收方之前构造，因此其点击仍更新声明方。

`onInput={State::edit(id)}` 的 `id` 在生成视图时取得快照，输入控件再把 `String` 作为最后一个实参传入。是否有事件载荷取决于 Rust 方法签名，不取决于事件名字。模板绑定的 `Callback` 只持有声明方的弱实体引用；手工创建的 `Callback::new` 持有自己的闭包，不与实例生命周期绑定。任务按实例和任务名隔离，通过代次和弱引用阻止被替换或卸载的请求更新当前状态。详见[事件和任务回归](../tests/consumer/src/interaction.rs)。
