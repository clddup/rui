# Rui 组件规范（0.3）

[快速接入](../README.md) · [完整组件测试](../tests/consumer/src/Fixture.rui) · [架构与扩展协议](architecture.md)

普通 Cargo 项目只依赖 `rui` 和构建期的 `rui-build`。应用定义数据和组件，Rui 管理挂载、事件和重绘；窗口与绘制交给 GPUI。示例和测试都是独立的消费者，框架没有指向它们的依赖。

## 文件、模块和编译

`rui_build::build()` 从调用方的 `src` 递归收集 `.rui`，跳过符号链接，按文件名排序，只写入该包的 `OUT_DIR/rui`。`rui::components!()` 在调用处声明生成的模块，通常在 crate 根调用一次。组件文件名（不含后缀）必须以大写字母开头，文件名和各级目录名均须是有效的 Rust 标识符。相同层级的组件和组件目录不能同名。目录保留层级，例如 `src/widgets/Card.rui` 对应 `crate::widgets::Card`。不要再手动声明同名 `mod widgets`。依赖名保留为 `rui`，生成代码通过 `::rui` 引用运行时。

每个组件文件包含一个可选的前置 `<script>` 和一个根元素，不需要 `<template>`。脚本按 Rust 模块项解析，允许 `use`、类型、函数、`impl` 和测试，不接受模块级 `let`。模板不能嵌入任意 Rust 函数。组件名、`render` 入口和缺省的 `Props` 由编译器生成。

[解析器](../crates/rui-syntax/src/) 保留标签、属性及 Rust 表达式的位置；[编译器](../crates/rui-compiler/src/) 绑定元素契约，生成 Rust 调用。详见[架构与扩展](architecture.md)。模板语法、未知内置属性和静态样式错误在构建阶段报告 `.rui` 路径、行、列。Rust 名称解析、借用和 Props 类型错误由 rustc 检查。用 [cargo rui check](../README.md#在原始组件中定位-rust-错误) 可附加原始组件位置；普通 Cargo 的 rustc 诊断仍可能指向生成文件。不要手改生成文件，也不要依赖 `rui::__private`。

## 内置控件

| 标签 | 用途 | 除 class、style 以外的接口 |
| --- | --- | --- |
| `div` | 布局与组合 | 子内容、可选 onClick |
| `text` | 文字容器，复用 div | 子内容、可选 onClick，不是可编辑文本 |
| `button` | 无预设视觉样式的按钮 | 子内容、可选 onClick、disabled、label（辅助功能名称，不替代可见内容）；可交互时支持 Tab、Shift-Tab、Enter 和空格 |
| `input` | 单行受控输入 | 必填 value、onInput，可选 onSubmit、placeholder、label、readonly、disabled，不接受子内容 |
| `textarea` | 多行受控编辑 | 属性同 input，Enter 换行，macOS ⌘Enter / 其他平台 Ctrl+Enter 提交 |
| `scroll` | 纵向滚动容器 | 子内容；需给定有限高度，如 `<scroll class="h-[240px]">...</scroll>`，不虚拟化 |

`button` 的 `label` 显式提供系统辅助功能名称，例如 `<button label="放大字号" onClick={State::larger}>+</button>`。框架不会从子树猜测按钮名称。`input` 把 `label` 直接设置在编辑器节点上；未传或全为空白时回退到非空 `placeholder`。普通输入会向辅助技术提供文本，不适合作密码框。

不要把输入框、按钮等独立交互控件嵌在按钮里。禁用按钮不会递归禁用子控件自身的键盘行为。`slot`、`fill` 是模板指令，不计入控件。标签、属性和循环变量不使用 `r#` 原始标识符；脚本和 Rust 表达式不受此限制。

## 窗口与资源

窗口 `try_run` 在启动前检查尺寸是否正且有限。原生窗口打开失败时报告错误并请求退出；在事件循环会返回的平台上将错误传给调用方。`run` 是返回错误时 panic 的便捷入口。

单窗口可沿用 `Window::try_run`。需要多个启动窗口或嵌入资源时，用同一个 `Application`，例如两个状态独立的编辑器：

```rust
let assets = rui::Assets::default().with("icons/records.svg", include_bytes!("records.svg"))?;
rui::Application::new()
    .assets(assets)
    .window(rui::Window::new("左侧"), Editor::render)
    .window(rui::Window::new("右侧"), Editor::render)
    .try_run()
```

`window_with(window, component, props)` 接收可克隆的根属性。各窗口可用不同根类型和 `CloseGuard`。应用先校验所有窗口，再依次启动，最后一个窗口关闭且没有待开的窗口时退出。运行中的组件可从事件返回 `Window::open` 或 `open_with` 任务，用回调得到的 `WindowHandle` 聚焦或请求关闭。见[运行期窗口](windows.md)和[独立应用用例](../xtask/fixtures/WindowDesk.rui)。资源名区分大小写，用 `/` 分隔，不允许空段、`.`、`..` 或重复键，不回退到文件系统。参见[工作台入口](../examples/workbench/src/main.rs)和[图标用法](../examples/workbench/src/DataDesk.rui)。

## 组合示例

`src/widgets/Action.rui`：

```jsx
<script>
pub struct Props {
    pub title: String,
    pub on_click: rui::Callback,
    pub children: rui::Children,
}
</script>

<div class="flex flex-col gap-3">
    <button label={props.title} onClick={props.on_click}>{props.title}</button>
    <slot />
</div>
```

`src/App.rui`：

```jsx
<script>
use crate::widgets::Action;

#[derive(Default)]
struct State(u32);

impl State {
    fn add(&mut self) { self.0 += 1; }
}
</script>

<Action title="增加" onClick={State::add}>
    <text>{state.0}</text>
</Action>
```

在 [首页示例](../README.md) 的窗口入口改用 `App::render` 即可。根组件未声明 `Props` 时，编译器提供空属性。`run` 和 `try_run` 每帧调用 `Props::default()`，不要求 `Clone`。

### 注入启动参数与初始化状态

需要传入配置或预加载的数据时，使用 `Window::new("编辑").try_run_with(App::render, App::Props { title })`。此入口每帧克隆传入的属性，只要求 `Clone + 'static`；大对象建议用 `Rc` 或 `Arc` 共享。以下组件不需要 `Default`：

```jsx
<script>
#[derive(Clone)]
pub struct Props { pub title: String }
struct State { draft: String }

#[rui::init]
fn initial(props: &Props) -> State {
    State { draft: props.title.clone() }
}

impl State {
    fn edit(&mut self, value: String) { self.draft = value; }
}
</script>
<input value={state.draft} onInput={State::edit}/>
```

`#[rui::init]` 只在组件脚本中的单个顶层函数上使用。签名由 Rust 按 `fn(&Props) -> State` 检查。初始化同步执行，不要在其中做耗时 I/O。首次挂载和卸载后重挂各运行一次；同一实例收到新属性、重绘或随业务键重排不会覆盖用户的编辑。

要阻止带着草稿关闭窗口，将 `rui::CloseGuard::default()` 的一个副本传给 `Window::close_guard`，另一个放进根属性。在修改数据、发起保存和处理结果时同步调用 `guard.set_blocked(saving || dirty)`。默认允许关闭。这只拦截 GPUI 正常关窗请求，不处理强退、崩溃或系统退出。见[窗口入口](../examples/notes/src/main.rs)与[状态更新](../examples/notes/src/Notes.rui)。

### 组件属性默认值

在 `.rui` 脚本的顶层 `Props` 的具名字段上，用 `#[rui::default]` 选择该字段类型的 `Default`，或用 `#[rui::default(表达式)]` 指定默认值。例：

```rust
pub struct Props {
    #[rui::default(1)]
    pub step: i32,
    #[rui::default]
    pub disabled: bool,
    pub on_step: rui::Callback<i32>,
}
```

这样 `<Stepper onStep={State::advance}/>` 与显式传 `step={1} disabled={false}` 等价。漏传 `onStep` 仍会导致编译失败。默认表达式在构建缺少该字段的属性时求值，重绘会再次执行，不应带副作用。`Option` 类型本身不表示可省略；需要省略时也要加标记。对可选回调，可像 [TextField](../crates/rui-kit/src/forms/TextField.rui) 一样再加 `#[builder(setter(into))]`，使方法绑定与 `Option<Callback>` 转发都能传入。

此机制适用于按 Rust 模块导入的大写组件，支持跨包和重命名；注册的控件仍使用注册契约。它不为整个 `Props` 实现 `Default`，也不改变 Rust 结构体字面量语法。已有 Rust 调用者若用字面量直接构造扩展过的 `Props`，要补字段或改用 `Props::builder().step(2).on_step(callback).finish_props()`；模板只需提供必填字段。启用后 `finish_props` 为保留字段名。

### 属性、插槽与回调

- 未声明默认值的组件按 Rust 结构体字面量构造 `Props`。跨模块使用时结构体及字段需公开。字符串字面量使用 `.into()`，其余 `{表达式}` 遵循 Rust 的类型与所有权规则。缺少字段、额外字段、类型不匹配会导致编译失败。
- `onClick={State::add}` 绑定当前组件的 `fn(&mut State)`，传给子组件时对应 `on_click: rui::Callback`。子组件可通过 `onClick={props.on_click}` 转发到按钮。对于未注册的大写组件，仅 `on` 后接大写字母的写法表示事件。`on_sale={true}` 是普通 Rust 属性。对于注册元素，属性类型由注册表决定。可选事件可转发普通回调或 `Option<rui::Callback<T>>`；大写组件的省略规则见上文。
- 组件标签内的内容在声明方作用域构建，作为 `children: rui::Children` 传入。接收方在内置元素下写一次 `<slot />` 消费这些内容。在接收方隐藏插槽不会卸载已经构建的子组件；若需卸载，在声明方用条件移除。未声明 `children` 默认值时不会自动补空插槽，可显式传 `children={rui::Children::default()}`。
- 从 Rust 直接传入根回调时可用 `rui::Callback::new(|value: String| println!("{value}"))`。它不绑定实例，不自动触发重绘；直到最后一个句柄（包括已排队的回调）释放，捕获值仍然有效。

### 命名插槽

将组件的不同区域声明为不同的 `rui::Children` 字段，不需要注册标签或维护字符串内容表。例如库内的 `Frame.rui`：

```jsx
<script>
pub struct Props {
    #[rui::default]
    pub header: rui::Children,
    pub children: rui::Children,
}
</script>
<div class="flex flex-col">
    <slot name="header"><text>未命名</text></slot>
    <slot />
</div>
```

调用方可控制标题内容，也可以完全省略 `fill`：

```jsx
<Frame>
    <fill name="header">
        {#if !state.title.is_empty()}
            <text>{state.title.clone()}</text>
        {/if}
    </fill>
    <text>正文</text>
</Frame>
```

`fill` 必须是大写组件的直接子节点。名称是静态 Rust 字段名，不允许使用 `children`、原始标识符或 `onClick` 等事件简写。同一字段只能填充一次，不能又写成属性。只传命名内容时，不会额外生成 `children` 字段。字段必填与否由接收方的 `#[rui::default]` 决定，而不是由有没有回退内容决定。

接收方可在任意子元素位置展开 `slot`；每个字段只能使用一次，不能在循环中消费。声明方构造的内容为空时（包括条件未命中），才在接收方构造回退子树。回退中的事件属于接收方，填充中的事件仍属于调用方。`fill` 和 `slot` 本身都不增加布局元素。对照实际的[第三方组件](../xtask/fixtures/InboxFrame.rui)、[独立消费者](../xtask/fixtures/Inbox.rui)和 [Panel](../crates/rui-kit/src/layout/Panel.rui)。

### 向父组件发送自定义事件

纯模板组件不必接触 GPUI。以独立库的[计数器](../tests/widget-lib/src/Counter.rui)为例，Props 中声明 `on_change: rui::Callback<usize>`。按钮使用 `onClick={State::increment(props.on_change)}` 把当前回调传给方法：

```rust
fn increment(&mut self, changed: rui::Callback<usize>) -> rui::Task<Self> {
    self.0 += 1;
    changed.send(self.0)
}
```

必须返回 `send` 的结果。框架在本次状态借用结束后从 UI 线程派发，不使用后台任务槽。接收方已卸载时忽略事件；发送方卸载不会撤销已排队的事件。父组件可用 `<Counter onChange={State::changed(1)} />` 绑定自己的处理方法，签名是 `fn changed(&mut self, id: usize, count: usize)`。见[因回调而卸载子组件的示例](../tests/consumer/src/LibraryEvents.rui)。

### 实例与更新

直接声明 `struct State` 启用本地状态，未使用 `#[rui::init]` 时需实现 `Default`。模板中的 `state` 是只读引用。无状态组件不创建状态实体。运行时以父实例路径与模板中的静态调用位置标识组件及可点击元素；同一组件在两处使用不会共享状态。GPUI 在连续渲染期间保留状态，每次重新传入当前的 Props 和插槽。

事件通过弱引用更新声明方的实例，调用方法后通知重绘。重绘本身不执行事件，也不重建已挂载状态。`button` 默认不设居中、间距、颜色或尺寸；`disabled={true}` 会移除点击处理。`text` 是可包含内容的容器；`{expr}` 按 `ToString` 转换。裸文本沿用 Rust 词法，特殊标点或需要保留首尾空白时使用字符串字面量，例如 `<text>"你好，世界！"</text>`。

## 受控输入、条件与列表

```jsx
<script>
#[derive(Default)]
struct State { names: [String; 2] }

impl State {
    fn rename(&mut self, id: usize, value: String) {
        self.names[id] = value;
    }
}
</script>

<div class="flex flex-col gap-3 p-4">
    {#each [1usize, 0] as id (id)}
        <input value={state.names[id]} placeholder="名称" onInput={State::rename(id)} />
    {/each}
    {#if state.names[0].is_empty()}
        <text>等待填写</text>
    {:else}
        <text>{state.names[0]}</text>
    {/if}
</div>
```

- `readonly` 保留编辑器焦点、选择和复制，`disabled` 移除焦点和编辑入口。两者均不响应用户改写或提交，仍可由父组件更新值；同时设置时以禁用为准。锁定期间不保留撤销历史。切换到锁定状态时若正处于预编辑，会取消预编辑并恢复最新模型。
- `textarea` 使用相同的受控同步、选择和预编辑保护。保留 LF 和制表符，回车与 CRLF 转为 LF。普通 Enter 不提交，组合键可触发可选 `onSubmit`。需要设定有限高度，也可用 Kit 的 `TextArea`。
- `input` 需要 `value` 和 `onInput: Callback<String>`；`placeholder` 和 `onSubmit: Callback<()>` 可选。`onInput` 必须把新值写回模型，否则下次渲染会恢复模型值。单行显示会移除模型中的回车、换行和制表符，但不因规范化主动回写模型。复用原生编辑器，不在每帧重设相同文本；组合输入期间推迟外部更改。系统 IME 候选框和取消组合边界仍需实机验证。
- `State::rename(id)` 在渲染时保存参数快照，触发时才调用 `rename`，把事件数据放在最后一个参数。最多 8 个捕获值，需要可克隆并满足 `'static`。传入借用行时请用 `row.id` 或 `*id` 等拥有所有权的值。不要在模板里直接修改 `state`。
- `each` 要求稳定的业务键，同一循环内按 `ToString` 后的结果判重。重复键会显示诊断并跳过整组挂载。示例中 `id` 为固定的业务编号，不是可变的显示位置。重排保持实例、焦点和光标；移除一帧后重新插入视为新实例。循环变量不能是 `state`、`props` 或以 `__` 开头的名字。不能在循环内重复消费插槽。
- `{#each}` 每次渲染会枚举当前列表。大数据集可选用 [VirtualList 或 Table](data.md)。参见[列表测试组件](../tests/consumer/src/List.rui)、[焦点测试组件](../tests/consumer/src/Focus.rui)及[载荷与捕获示例](../tests/consumer/src/Extensions.rui)。

## 渲染上下文

`{#provide expression}...{/provide}` 在一个元素的子节点中提供有类型的值。表达式每次渲染求值一次，值须拥有所有权并满足 `'static`。不要直接从 `&State` 移出非 Copy 值，可用 `.clone()`。块不产生布局节点，不改变组件身份。模板与原生组件可在构造时使用 `rui::context::<T>()` 获得最近的 `Option<Rc<T>>`，Rust 代码可用 `rui::provide(value, || ...)` 建立相同作用域。

- 子树可以覆盖同类型的值，不同类型互不影响。离开块、发生展开或进入另一个根渲染时恢复或隔离；这不是跨线程共享的状态仓库，也不建立额外的响应式订阅。
- 它只作用于同步构造，延迟事件、任务和后续绘制需要事先捕获值。插槽在声明方构造，接收方再包裹 `<slot />` 不能重新着色。请把块放在调用组件的外层。
- 块体生成一个 `FnOnce` 闭包；块内 Rust 表达式的 `return` 只退出该闭包。循环内的插槽限制和单次消费规则照常生效。

实际用法见[组件库主题](kit.md#主题和工作台)。

## 异步任务

事件方法可返回 `()` 或 `rui::Task<Self>`。例如 `load` 返回拥有数据的 `Send + 'static` Future 时：

```rust
fn reload(&mut self) -> rui::Task<Self> {
    rui::Task::<Self>::run("load", load(), |state, result| state.data = result)
}
fn cancel(&mut self) -> rui::Task<Self> {
    rui::Task::cancel("load")
}
```

任务名只在当前实例内有效。后台执行 Future，结果在 UI 线程应用，回写前检查所有者和任务代次。替换同名任务、显式取消或卸载会使旧结果失效；这不会撤销已发送的请求或其他外部副作用。需要特定异步运行时的库仍需自行接入。见[可运行的任务组件](../tests/consumer/src/widgets/Worker.rui)。

## 样式

| 属性族 | 例子与约束 |
| --- | --- |
| 布局 | `block`、`hidden`、`flex`、`flex-col`、`flex-1`、`grow-2`、`items-center`、`justify-between` 等。方向、对齐不隐式开启 Flex。 |
| 间距 | `p-3.5`、`px-7`、`mt-auto`、`gap-y-2`；非负裸数 n 为 n/4 rem，显式长度如 `p-[9px]`、`gap-[1.2rem]`。 |
| 尺寸 | `size-full`、`w-1/2`、`min-w-[120px]`、`max-h-[75%]`；尺寸裸数使用间距比例。 |
| 字体与颜色 | `text-lg`、`text-[18px]`、`font-550`、`rounded-lg`、`bg-[#6244db]`、`text-[#ffffff]`。颜色为六位 RGB。字号和圆角裸数为 px。 |
| 动态 class | `class={["p-4", state.classes(), "px-2"]}`。静态字面量在构建时校验，动态字符串逐次解析；无效动态项输出诊断并跳过。 |
| 边框 | `border` 为 1px，`border-0`、`border-2`、`border-[1.5px]`、`border-[0.1rem]` 设置四边宽度。配合 `border-[#6244db]` 设置颜色；只设宽度不保证可见。 |
| 内联长度 | `style={{ width: 80, font_size: state.size, border_width: 2 }}`。尺寸、间距、字号、边框宽度和圆角等使用非负逻辑像素。 |
| 内联颜色 | `style={{ background_color: 0xffffff, text_color: 0x202338, border_color: state.accent }}`。三者都要求 `u32` 的 `0xRRGGBB`；超出 24 位会报告并跳过该声明。 |

顺序从左到右，内联声明最后应用，与模板属性顺序无关。`p-4 px-2` 只覆盖左右内边距。完整内置语义见[共享规则](../crates/rui-style/src/lib.rs)，并非完整 Tailwind CSS 实现。
