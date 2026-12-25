# Rui 组件规范（0.4.0 开发中）

[快速接入](../README.md) · [完整组件测试](../tests/consumer/src/Fixture.rui) · [架构与扩展协议](architecture.md)

普通 Cargo 项目只依赖 `rui` 和构建期的 `rui-build`。应用定义数据和组件，Rui 管理挂载、事件和重绘；窗口与绘制交给 GPUI。示例和测试都是独立的消费者，框架没有指向它们的依赖。

## 文件、模块和编译

`rui_build::build()` 从调用方的 `src` 递归收集 `.rui`，跳过符号链接，按文件名排序，只写入该包的 `OUT_DIR/rui`。`rui::components!()` 在调用处声明生成的模块，通常在 crate 根调用一次。组件文件名（不含后缀）必须以大写字母开头，文件名和各级目录名均须是有效的 Rust 标识符。相同层级的组件和组件目录不能同名。目录保留层级，例如 `src/widgets/Card.rui` 对应 `crate::widgets::Card`。不要再手动声明同名 `mod widgets`。依赖名保留为 `rui`，生成代码通过 `::rui` 引用运行时。

**0.4.0 是破坏性更新。** 每个 `.rui` 文件只定义一个函数组件。0.3.x 的 `<script>`、文件顶层裸模板以及与新语法混写的文件都会报错；没有兼容模式或自动迁移。下面是完整的无状态组件 `src/App.rui`：

```jsx
const NAME: &str = "Rui";

fn App() -> View {
    let title = format!("你好，{NAME}");
    return (
        <text>{title}</text>
    );
}
```

- **文件顶层**可以写普通 Rust 模块项，如 `use`、常量、类型、辅助函数、`impl` 和测试，不能直接写 `let`。组件函数名必须与文件名去掉 `.rui` 后完全一致。签名固定为 `fn App() -> View`（替换 `App` 即可），无属性、可见性修饰符、`async` 等限定符、参数或泛型。`View` 不需要导入。顶层函数的裸 `-> View` 返回类型保留给组件；返回原生视图的普通辅助函数请写 `-> rui::native::View`。对外仍使用编译器生成的 `App::render`，不直接调用 `App()`。
- **函数体**可以先写 `let`、函数调用等 Rust 语句，末尾必须用 `return (<div/>);` 这样的形式返回一个根元素，括号和分号都不能省。只支持这一个模板返回位置，不支持多个 JSX 返回分支或把标签嵌入任意 Rust 表达式。条件和列表可以写在根元素内部。
- **每次渲染**先绑定本次的 `props` 和有状态组件的 `state: &State`（选用投影时以 `view` 替代 `state`），再执行局部语句并构造模板。`let` 的结果不会跨帧保留；跨帧数据放在实例的 `State` 中。组件函数体顶层的局部绑定（包括解构出的名字）不能叫 `state`、`props`，也不能以 `__` 开头。投影组件还要保留 `view`。
- **借用与所有权**遵循 Rust 规则。比如 `let title = &state.title;` 可供本次渲染读取；不能从 `&State` 移出 `String`。普通属性按值接收时可用 `state.title.clone()`。接收方声明了 `#[rui::text]` 时推荐传 `&state.title`。从 `props` 移出字段后也不能再使用该字段。

[解析器](../crates/rui-syntax/src/) 保留标签、属性及 Rust 表达式的位置；[编译器](../crates/rui-compiler/src/) 绑定元素契约，生成 Rust 调用。详见[架构与扩展](architecture.md)。模板语法、未知内置属性和静态样式错误在构建阶段报告 `.rui` 路径、行、列。Rust 名称解析、借用和 Props 类型错误由 rustc 检查。用 [cargo rui check](../README.md#在原始组件中定位-rust-错误) 可附加原始组件位置；普通 Cargo 的 rustc 诊断仍可能指向生成文件。不要手改生成文件，也不要依赖 `rui::__private`。

## 常见错误速查

| 现象 | 检查与修复 |
| --- | --- |
| `missing field`，字段明明是 `Option<T>` | 可容纳 `None` 不等于可以省略。显式传 `{None}`，或在声明处加 `#[rui::default]`。有其他默认字段时还可能看到 builder 的缺参诊断。 |
| `expected Callback<String>` 或 `IntoHandler` 不满足 | `onInput={State::edit(id)}` 要求先接收捕获的 `id`，最后接收输入的 `String`。转发回调直接写 `onChange={props.on_change}`，不要加 `.clone()`。 |
| 循环中借用逃逸、重排后状态跟错行 | 捕获拥有所有权的业务 ID，而不是临时借用；键也使用该 ID，不能用排序位置。只传需要的字段，避免每行复制整份数据。 |
| `Children` 被移动或插槽颜色没有变化 | 插槽只消费一次，不能在循环里重复展开。`#provide` 应包住声明内容的调用点，接收方包住 `<slot/>` 已经太晚。 |
| 延迟回调读不到上下文，或任务结果消失 | 渲染上下文仅在同步构造时有效，先取出需要的值。事件必须返回任务；同实例同名任务会替换旧任务，卸载后旧结果不会回写。 |

用 `cargo rui check` 定位原始 `.rui` 行列。若映射失效，保留的 rustc 错误仍是诊断依据，不要直接改生成文件。见[仓库外诊断用例](../xtask/src/standalone.rs)。

## 内置控件

| 标签 | 用途 | 除 class、style 以外的接口 |
| --- | --- | --- |
| `div` | 布局与组合 | 子内容、可选 onClick、commands 与 onCommand、onDropFiles 与 drag_over_color |
| `text` | 文字容器，复用 div | 同 div，不是可编辑文本；不会自动创建独立辅助文字节点。需要可朗读的单行文字可用 [Kit](kit.md) 的 `<Label text={message}/>` |
| `button` | 不预设布局，带默认交互反馈的按钮 | 子内容、可选 onClick、disabled、label（辅助功能名称，不替代可见内容）；可交互时支持 Tab、Shift-Tab、Enter 和空格 |
| `input` | 单行受控输入 | 必填 value、onInput，可选 onSubmit、placeholder、placeholder_color（0xRRGGBB，仅当前字段）、label、readonly、disabled，不接受子内容 |
| `textarea` | 多行受控编辑 | 属性同 input，Enter 换行，macOS ⌘Enter / 其他平台 Ctrl+Enter 提交 |
| `scroll` | 纵向滚动容器 | 子内容；需给定有限高度，如 `<scroll class="h-[240px]">...</scroll>`，不虚拟化 |
| `image` | [原色位图](#图片与图标) | 必填 src（内置资源键或 [rui::Image](#运行时加载外部图片)），可选 fit、alt，不接受子内容 |
| `icon` | [单色 SVG](#图片与图标) | 必填 path，可选 size、color、label，不接受子内容 |

普通 `div` / `text` 的 `onClick` 在左键按下、仍命中同一元素并松开时执行。仅记录按压不要求整窗刷新；更新仍由 State、Store 或原生通知驱动。按住时换绑使用最新回调，卸载重挂或切换到另一种交互实现会取消本次按压。需要键盘激活、焦点或按压反馈时应使用 `button`，不要为追求[点击回放](performance.md#rui-核心普通容器点击)把按钮换成容器。

`button` 的 `label` 显式提供系统辅助功能名称，例如 `<button label="放大字号" onClick={State::larger}>+</button>`。框架不会从子树猜测按钮名称。`input` 把 `label` 直接设置在编辑器节点上；未传或全为空白时回退到非空 `placeholder`。普通输入会向辅助技术提供文本，不适合作密码框。

不要把输入框、按钮等独立交互控件嵌在按钮里。禁用按钮不会递归禁用子控件自身的键盘行为。`slot`、`fill` 是模板指令，不计入控件。标签、属性和循环变量不使用 `r#` 原始标识符；普通 Rust 模块项和表达式不受此限制。

## 系统剪贴板

从事件方法返回 `Task<Self>`，不需要注册复制控件。例如在 `impl State` 中：

```rust
fn copy(&mut self) -> rui::Task<Self> {
    rui::clipboard::write_text(self.body.clone())
}

fn paste(&mut self) -> rui::Task<Self> {
    rui::clipboard::read_text(|state: &mut Self, result| match result {
        Ok(Some(text)) => state.body = text,
        Ok(None) => (),
        Err(e) => state.error = Some(e.to_string()),
    })
}
```

写入在 UI 线程派发，平台没有成功回执，反馈应写“已请求复制”。读取异步返回；组件卸载后不回写。`Ok(Some(String::new()))` 表示空文本，`Ok(None)` 表示没有文本条目。只拼接按顺序返回的文本，不添加分隔符，不把文件路径转换成文本。平台明确报错时返回 `rui::clipboard::ReadError`：`Unavailable`、`Denied(reason)` 或 `UnsupportedContent`。

图片用 `rui::clipboard::write_image(EncodedImage { format: ImageFormat::Png, bytes })` 和 `read_image(callback)`。`EncodedImage` 和 `ImageFormat` 也在 `rui::clipboard` 内。支持 PNG、JPEG、GIF、WebP、BMP 和 TIFF 的编码字节，不解码、不验证，也不将路径或文本当成图片。读取后端实际给出的第一张图片；没有图片返回 `Ok(None)`，首张格式不支持则返回 `UnsupportedContent`。系统可能优先返回文件、文本或重新编码图片；不保证写入成功和逐字节往返。

## 外部文件拖入

给 `div` 或 `text` 设置 `onDropFiles={State::receive}`，处理方法接收 `Vec<std::path::PathBuf>`。可选 `drag_over_color={0x3478ed}` 在拖入时临时改变背景，不改变布局。见[嵌套拖放区](../tests/consumer/src/FileDrop.rui)。

- 仅传递后端提供的路径，不打开文件，不保证存在、可读或一定是普通文件。不要把拖入视为覆盖授权。
- 取消、空列表、包含空路径、模态焦点锁或当前窗口提示框打开时不派发。嵌套区域可能同时高亮，提交只交给命中的最内层接收区一次。

## 文件选择和键盘命令

`rui::dialogs::open_file(callback)`、`choose_directory(callback)` 和 `save_file(directory, suggested_name, callback)` 均返回 `Task<State>`，只让用户选择路径，不会打开、保存或覆盖文件。保存的建议名是 `Option<String>`，不能含路径分隔符。回调在 UI 线程接收 `&mut State` 和 `rui::dialogs::Selection`，可以返回 `()`，也可以返回下一项 `Task<State>`，例如用 `Task::run` 在后台读取文件。组件卸载后不会再调用回调或启动后续任务。

- `Ok(Some(path))` 是一个 `PathBuf`；`Ok(None)` 表示取消，不应清空草稿。
- `Err(DialogError::…)` 区分不支持的平台 `Unsupported`、响应通道关闭 `Unavailable`、返回路径不符合单选约定 `InvalidSelection`、非法建议名 `InvalidName` 和后端错误 `Platform(message)`。

使用 `rui::dialogs::message(消息, 确认按钮文字, 回调)` 显示消息，回调结果为 `Result<(), DialogError>`。`confirm(问题, 确认文字, 取消文字, 回调)` 返回的任务只在明确确认时传入 `Ok(true)`；取消是 `Ok(false)`。标题或按钮文字为空、确认和取消同名时返回 `InvalidPrompt`；同一窗口仍有提示时返回 `Busy`。不可将错误视为授权。两者在组件原窗口请求显示；平台可能使用 GPUI 窗口内提示，不能假设有原生按键、完整模态拦截或固定按钮顺序。请在等待时保护草稿，见[放弃修改](../examples/notes/src/Notes.rui)。

在现有 `div` 或 `text` 上同时传 `commands`（`&'static [rui::Command]`）和 `onCommand`，例如 `<div commands={&[Command::Save]} onCommand={State::command}>…</div>`。先 `use rui::Command;`，再定义 `fn command(&mut self, command: Command)`，需要异步操作时返回 `rui::Task<Self>`。见[片段库](../examples/notes/src/Notes.rui)。

- macOS 用 ⌘，其他桌面平台用 Ctrl。`New`、`Open`、`Save` 对应 N、O、S；`SaveAs` 额外按 Shift+S。建议用当前状态计算允许列表，处理器内也复核，防止连续操作。
- 命令只沿**当前焦点所在子树**冒泡，不是全局快捷键。子控件先处理，最内层允许该命令的容器处理一次，不允许则继续向外冒泡。没有焦点时不会经过该容器；启用[原生菜单](windows.md#原生应用菜单)后，根容器可提供不参与 Tab 顺序的默认焦点。
- 弹窗焦点锁定、Rui 编辑器输入法预编辑、按住重复、字符输入优先或已阻止默认行为时，不分派这些命令。不会注册裸字符、Tab、Enter 或常用剪贴板快捷键。

## 窗口与资源

窗口 `try_run` 在启动前检查尺寸是否正且有限。原生窗口打开失败时报告错误并请求退出；在事件循环会返回的平台上将错误传给调用方。`run` 是返回错误时 panic 的便捷入口。

### 图片与图标

把图片和图标放进 `src/assets/`，键相对于该目录。脚手架的 `rui::run!(window, App::render)` 已装入当前包的资源并返回 `std::io::Result<()>`。无需修改入口或构建脚本，运行时不用带资源目录。

```jsx
use rui::Icon;

fn Profile() -> View {
    return (
        <div class="flex items-center gap-2">
            <image class="size-[48px] rounded-full" src="avatar.png" fit="cover" alt="头像" />
            <Icon path={rui::asset!("icons/edit.svg")} size={18.} color={0x2563eb} label="编辑" />
            <icon path="icons/star.svg" class="size-[20px] text-[#f59e0b]" />
        </div>
    );
}
```

- `image` 保留原色。建议同时指定宽高，给图片预留空间。`fit` 默认 `contain`（等比完整显示），也支持 `cover`（等比填满并裁剪）、`fill`（拉伸）、`none`（原尺寸）、`scale-down`（只缩小）。未知字面量在编译时报告错误，未知动态值回退到 `contain`。
- `Icon` 将 SVG 当作单色蒙版，默认继承文字颜色，显式 `color={0xRRGGBB}` 优先。默认边长 16，`size` 为浮点数，范围 1–1024。需要 `class` 或 `style` 时用免导入的内置 `<icon/>`。已有的 `use rui_kit::Icon;` 可继续使用，默认颜色仍为 Kit 主题的 `ink`，无需再导入同名组件。
- 有意义的图片用 `alt`、图标用 `label` 提供辅助名称，装饰性资源可省略。可点击图标应放进带 `label` 和 `onClick` 的 `button`，图标本身不负责交互。

这里的图标指**界面 SVG**。Finder、Dock 和 EXE 使用的[应用图标](tooling.md#应用名称与图标)推荐放在 `resources/app-icon.png`，单独配置；[状态栏图标](windows.md#macos-状态栏系统托盘)可用 `include_bytes!` 传给 `Tray`。两者都不通过界面资源表配置。

- `rui::asset!("…")` 校验当前包的静态键，返回 `String`，也适用于第三方组件。内置小写标签的字符串字面量会检查相对键格式和扩展名，不检查键是否存在；运行时只精确查询已注册的资源，缺失时不读磁盘或网络。组件库自己的资源不会自动汇入应用；需要由应用显式合并或提供键。
- 构建器递归扫描 `src/assets`，按键排序，扩展名不区分大小写。未建目录时生成空表。位图仅支持静态 PNG、JPEG、WebP，单文件最多 32 MiB，宽高各 1–8192 像素，总计最多 16,777,216 像素。目录下这些格式的文件即使没有引用也会校验，升级时请移走无关文件。SVG 图标必须有可绘制内容，不支持 DTD、`image`、`feImage` 或外部 `href`。校验后嵌入同一份字节。手动 `Assets::with` 仅校验名称，数据应来自可信来源。
- 自动和手工资源都用 UTF-8 相对键，保留大小写；禁止链接、穿越路径、Windows 保留名称和非法字符。重复键（包括仅大小写不同）报错，不静默覆盖。

库可以在自己的 crate 导出 `pub fn assets() -> std::io::Result<rui::Assets> { rui::assets!() }`。例如分别使用 `src/assets/mail/edit.svg`、`src/assets/chat/edit.svg`，宿主启动前一次性组装：

```rust
let assets = rui::assets!()?.merge(mail::assets()?)?.merge(chat::assets()?)?;
rui::Application::new().assets(assets).window(window, App::render).try_run()
```

合并移动资源表，不复制资源字节，不自动添加命名空间。重复调用 `Application::assets` 是替换而非追加。

不需要自动资源的单窗口仍可使用 `Window::try_run`。根参数、多窗口或手动追加资源时可以显式传入资源表，例如：

```rust
let assets = rui::assets!()?.with("extra.svg", include_bytes!("extra.svg"))?;
rui::Application::new()
    .assets(assets)
    .window(rui::Window::new("左侧"), Editor::render)
    .window(rui::Window::new("右侧"), Editor::render)
    .try_run()
```

`window_with(window, component, props)` 接收可克隆的根属性。各窗口可用不同根类型和 `CloseGuard`。应用先校验所有窗口，再依次启动，默认在最后一个窗口关闭且没有待开的窗口时退出。运行中的组件可从事件返回 `Window::open` 或 `open_with` 任务，用回调得到的 `WindowHandle` 聚焦或请求关闭。见[运行期窗口](windows.md)和[独立应用用例](../xtask/fixtures/WindowDesk.rui)。资源名区分大小写，用 `/` 分隔，不允许空段、`.`、`..` 或重复键，不回退到文件系统。参见[工作台入口](../examples/workbench/src/main.rs)和[图标用法](../examples/workbench/src/DataDesk.rui)。

### 运行时加载外部图片

客户可以把头像、品牌图放在安装目录以外，修改配置后不必重新编译或签名。**字符串始终是内置资源键**，不是文件路径或网址。外部图片要由 Rust 显式读取，赋给状态后使用同一个标签：

```jsx
<image src={state.avatar} fit="cover" class="size-[64px] rounded-full" alt="头像" />
```

把 `avatar` 声明为 `rui::Image`，初始值可以是 `rui::Image::asset(rui::asset!("default.png"))`。模板借用字段，不移走状态，不复制像素。以下方法在组件事件里返回任务；`path` 由应用从可信配置或文件选择器取得：

```rust
fn change_avatar(&mut self, path: std::path::PathBuf) -> rui::Task<Self> {
    rui::Task::run("avatar", async move { rui::Image::from_file(path) },
        |state: &mut Self, result| match result {
            Ok(image) => state.avatar = image,
            Err(error) => eprintln!("保留上一张头像：{error}"),
        })
}
```

- `Image::from_file(path)` 同步读取文件；`Image::from_bytes(&bytes)` 接收应用已经取得的数据。两者按文件内容识别静态 PNG、JPEG、WebP，沿用上面的大小和尺寸限制，并处理 EXIF 方向。不要在渲染表达式里读取或解码。
- 每次成功加载都是新的图片快照。覆盖同名文件后需重新调用加载方法，不会自动监听磁盘。同一实例使用同名任务时，过期任务结果不会覆盖最新请求。外部文件权限、下载和配置格式由应用管理。
- [完整示例](../tests/core/src/ExternalImage.rui)及[入口](../tests/core/examples/external_image.rs)：创建 `profile.json`，内容为 `{"avatar":"photos/me.png"}`，把图片放在配置旁的 `photos/` 下。从仓库运行 `cargo run -p rui-core-probe --example external_image -- /path/to/profile.json`。启动时若加载失败，显示内置图片；更改文件或配置后点「重新加载」，出错会显示原因并保留上一张图。
- 这是示例应用自己的配置，**不是**构建用的 `Rui.toml`。示例以配置文件所在目录解析相对路径，也允许绝对路径，不限制越级路径。只使用可信的本地配置；不要将未验证的第三方路径直接传给 `from_file`。

## 组合示例

`src/widgets/Action.rui`：

```jsx
pub struct Props {
    pub title: String,
    pub on_click: rui::Callback,
    pub children: rui::Children,
}

fn Action() -> View {
    return (
        <div class="flex flex-col gap-3">
            <button label={props.title} onClick={props.on_click}>{props.title}</button>
            <slot />
        </div>
    );
}
```

`src/App.rui`：

```jsx
use crate::widgets::Action;

#[derive(Default)]
struct State(u32);

impl State {
    fn add(&mut self) { self.0 += 1; }
}

fn App() -> View {
    return (
        <Action title="增加" onClick={State::add}>
            <text>{state.0}</text>
        </Action>
    );
}
```

在 [首页示例](../README.md) 的窗口入口改用 `App::render` 即可。根组件未声明 `Props` 时，编译器提供空属性。默认窗口入口要求根属性实现 `Default + Clone`。每次挂载第一次构建时创建一次默认值，后续构建克隆它；隐藏后恢复沿用原值，关闭重开则重新挂载。独立窗口默认不共享 Store。自定义 Clone 应保持来源身份。普通子组件的签名不变。

显式输入可以用 `Root::with_props`、`Root::mount_with` 或窗口的 `*_with`。必须逐次生成或不能克隆的根输入，可显式选择工厂；只克隆工厂句柄，工厂每次渲染都会被调用，不要在里面创建要持续订阅的 Store：

```rust
let (render, factory) = rui::native::root_factory(App::render, App::Props::default);
rui::Window::new("应用").try_run_with(render, factory)
```

### 注入启动参数与初始化状态

需要传入配置或预加载的数据时，使用 `Window::new("编辑").try_run_with(App::render, App::Props { title })`。此入口每帧克隆传入的属性，只要求 `Clone + 'static`；大对象建议用 `Rc` 或 `Arc` 共享。以下 `src/App.rui` 的 `Props` 和 `State` 都不需要 `Default`：

```jsx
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

fn App() -> View {
    return (
        <input value={state.draft} onInput={State::edit}/>
    );
}
```

每个文件最多用一次 `#[rui::init]`，标在顶层初始化函数上，不能标在组件函数上。签名由 Rust 按 `fn(&Props) -> State` 检查。初始化同步执行，不要在其中做耗时 I/O。首次挂载和卸载后重挂各运行一次；同一实例收到新属性、重绘或随业务键重排不会覆盖用户的编辑。

要阻止带着草稿关闭窗口，将 `rui::CloseGuard::default()` 的一个副本传给 `Window::close_guard`，另一个放进根属性。在修改数据、发起保存和处理结果时同步调用 `guard.set_blocked(saving || dirty)`。默认允许关闭。这只拦截 GPUI 正常关窗请求，不处理强退、崩溃或系统退出。见[窗口入口](../examples/notes/src/main.rs)与[状态更新](../examples/notes/src/Notes.rui)。

### 组件属性默认值

在 `.rui` 文件顶层声明的 `Props` 的具名字段上，用 `#[rui::default]` 选择该字段类型的 `Default`，或用 `#[rui::default(表达式)]` 指定默认值。例：

```rust
pub struct Props {
    #[rui::default(1)]
    pub step: i32,
    #[rui::default]
    pub disabled: bool,
    pub on_step: rui::Callback<i32>,
}
```

这样 `<Stepper onStep={State::advance}/>` 与显式传 `step={1} disabled={false}` 等价。漏传 `onStep` 仍会导致编译失败。默认表达式在构建缺少该字段的属性时求值，重绘会再次执行，不应带副作用。`Option` 类型本身不表示可省略；需要省略时也要加标记。对可选回调，推荐使用下文的 `#[rui::optional]`。旧的 `#[rui::default]` 搭配 `#[builder(setter(into))]` 仍然有效。

此机制适用于按 Rust 模块导入的大写组件，支持跨包和重命名；注册的控件仍使用注册契约。它不为整个 `Props` 实现 `Default`，也不改变 Rust 结构体字面量语法。已有 Rust 调用者若用字面量直接构造扩展过的 `Props`，要补字段或改用 `Props::builder().step(2).on_step(callback).finish_props()`；模板只需提供必填字段。启用后 `finish_props` 为保留字段名。

### 文本属性与可选回调

[Notes](../examples/notes/src/Notes.rui) 中，搜索词来自只读状态，正文来自借用的笔记。下例统一采用[修订设计](authoring-design.md#01-属性传递)推荐的显式借用。

```jsx
<TextField value={&state.query} onInput={State::search}/>
<TextArea value={&note.body} onInput={State::write(state.session, note.id)}/>
```

TextField、TextArea 和 SearchField 的 `value` 已声明为文本。自定义组件在顶层具名 Props 字段上选择同样的行为。

```rust
pub struct Props {
    #[rui::text]
    pub value: String,
    pub on_input: rui::Callback<String>,
    #[rui::optional]
    pub on_submit: Option<rui::Callback>,
}
```

- `#[rui::text]` 要求字段写作 `String` 或 `std::string::String`，可叠加 `#[rui::default]`。`&state.query`、`&view.draft.title` 及 `&row.title` 按 `&str` 读取一次，构造一份拥有所有权的文本。两个接收者各构造一份。`649ce27` 在部分上下文允许省略 `&`，但无关语句宏可能使其无法编译。该推断不作稳定承诺。旧版未标记组件可用 `state.query.clone()`。
- `props.value`、局部字符串和 `format!(…)` 的结果按值移动。之后还要读取时，用 `&props.value` 等明确借用。索引、方法返回值、被局部绑定遮蔽的同名变量按 Rust 原规则处理。普通属性保留原类型。
- `#[rui::optional]` 支持 `Option<Callback>` 和 `Option<Callback<T>>`。省略时为 `None`，可以传具名方法、回调或可选回调。不要再叠加默认值或 builder 标记。普通 `Option<T>` 仍然需要显式传值或声明默认值。
- 高级兼容入口仅供封装作者使用。应用层继续使用 `value`。封装内置 `input` 和 `textarea` 时，最后一次使用字符串可写 `ownedValue={props.value}` 直接移交。它与 `value` 互斥。保留 `value` 时仍走显示转换。移交不改变编辑器内部的文本同步和输入事件。

### 属性、插槽与回调

- 未启用上述字段标记的普通组件按 Rust 结构体字面量构造 `Props`。跨模块使用时结构体及字段需公开。字符串字面量使用 `.into()`，其余 `{表达式}` 遵循 Rust 的类型与所有权规则。缺少字段、额外字段、类型不匹配会导致编译失败。
- `onClick={State::add}` 绑定当前组件的 `fn(&mut State)`，传给子组件时对应 `on_click: rui::Callback`。子组件可通过 `onClick={props.on_click}` 转发到按钮。对于未注册的大写组件，仅 `on` 后接大写字母的写法表示事件。`on_sale={true}` 是普通 Rust 属性。对于注册元素，属性类型由注册表决定。可选事件可转发普通回调或 `Option<rui::Callback<T>>`；大写组件的省略规则见上文。
- 组件标签内的内容在声明方作用域构建，作为 `children: rui::Children` 传入。接收方在内置元素下写一次 `<slot />` 消费这些内容。在接收方隐藏插槽不会卸载已经构建的子组件；若需卸载，在声明方用条件移除。未声明 `children` 默认值时不会自动补空插槽，可显式传 `children={rui::Children::default()}`。
- 从 Rust 直接传入根回调时可用 `rui::Callback::new(|value: String| println!("{value}"))`。它不绑定实例，不自动触发重绘；直到最后一个句柄（包括已排队的回调）释放，捕获值仍然有效。

模板里的 `<slot/>` 和 `{#each}` 自动复用已有的子节点存储，写法不变。编写第三方原生组件时，可以用 `node.children(props.children.into_views())` 直接挂载，单个子节点无需先转成临时 Vec。原有的 `props.children.into_iter()` 仍返回 `std::vec::IntoIter`。

接收方暂时不显示某个插槽，不等于声明方删除了它。模板传入的插槽内容若包含保留组件或保留按钮，框架在该插槽内按原高度走普通构建，避免跳过隐藏期间的子状态、订阅和任务。移除声明或更换键仍会卸载。此规则不改变普通容器或插槽外的缓存策略，也不替任意原生代码推断插槽边界。

### 命名插槽

将组件的不同区域声明为不同的 `rui::Children` 字段，不需要注册标签或维护字符串内容表。例如 `src/Frame.rui`：

```jsx
pub struct Props {
    #[rui::default]
    pub header: rui::Children,
    pub children: rui::Children,
}

fn Frame() -> View {
    return (
        <div class="flex flex-col">
            <slot name="header"><text>未命名</text></slot>
            <slot />
        </div>
    );
}
```

调用方 `src/Page.rui` 可控制标题内容，也可以完全省略 `fill`：

```jsx
use crate::Frame;

#[derive(Default)]
struct State { title: String }

fn Page() -> View {
    return (
        <Frame>
            <fill name="header">
                {#if !state.title.is_empty()}
                    <text>{state.title.clone()}</text>
                {/if}
            </fill>
            <text>正文</text>
        </Frame>
    );
}
```

`fill` 必须是大写组件的直接子节点。名称是静态 Rust 字段名，不允许使用 `children`、原始标识符或 `onClick` 等事件简写。同一字段只能填充一次，不能又写成属性。只传命名内容时，不会额外生成 `children` 字段。字段必填与否由接收方的 `#[rui::default]` 决定，而不是由有没有回退内容决定。

显式属性之后，默认内容和命名填充按源码顺序各求值一次，再交给接收方按槽布局。比如 `<Card>{a()}<fill name="header">{b()}</fill>{c()}</Card>` 依次执行 `a、b、c`，即使 `header` 显示在最上面。依赖旧版先执行命名填充的代码，请把顺序明确写在渲染函数的局部语句中。`#if let` 的模式绑定不要使用编译器保留的 `__` 前缀，也不要在展开 `slot` 的分支里遮蔽 `props`。

接收方可在任意子元素位置展开 `slot`；每个字段只能使用一次，不能在循环中消费。声明方构造的内容为空时（包括条件未命中），才在接收方构造回退子树。回退中的事件属于接收方，填充中的事件仍属于调用方。`fill` 和 `slot` 本身都不增加布局元素。对照实际的[第三方组件](../xtask/fixtures/InboxFrame.rui)、[独立消费者](../xtask/fixtures/Inbox.rui)和 [Panel](../crates/rui-kit/src/layout/Panel.rui)。

### 向父组件发送自定义事件

函数组件不必接触 GPUI。以独立库的[计数器](../tests/widget-lib/src/Counter.rui)为例，Props 中声明 `on_change: rui::Callback<usize>`。按钮使用 `onClick={State::increment(props.on_change)}` 把当前回调传给方法：

```rust
fn increment(&mut self, changed: rui::Callback<usize>) -> rui::Task<Self> {
    self.0 += 1;
    changed.send(self.0)
}
```

必须返回 `send` 的结果。框架在本次状态借用结束后从 UI 线程派发，不使用后台任务槽。接收方已卸载时忽略事件；发送方卸载不会撤销已排队的事件。父组件可用 `<Counter onChange={State::changed(1)} />` 绑定自己的处理方法，签名是 `fn changed(&mut self, id: usize, count: usize)`。见[因回调而卸载子组件的示例](../tests/consumer/src/LibraryEvents.rui)。

### 组件库的可复用行为

普通组件库不需要注册新标签，也不需要持有 GPUI 窗口。`use rui::primitives::{Outlet, Region};` 与普通组件导入方式相同。大写组件允许 `pub type Props = crate::Dialog::Props;` 这样共用现有无默认值的属性结构，见 [Drawer](../crates/rui-kit/src/overlay/Drawer.rui)。

**事件转换。** 已有 `Callback<String>` 时，可以写 `onClick={props.on_input.map_input(|()| String::new())}`。子组件触发点击时才把 `()` 转成字符串；不为转发挂一个 State。`filter_map_input` 返回 `None` 时不派发，例如 [ColorPicker](../crates/rui-kit/src/forms/ColorPicker.rui) 过滤取整后相同的值。方法调用表达式在构建时求值，返回的必须是匹配类型的回调（可选事件也接受 Option），不要把业务动作直接写成构建期调用。映射函数应拥有其捕获值，不能借用渲染帧。

**按需插槽。** 固定内容用 `Children` 和 `<slot/>`，只消费一次。库需要把每行的标签和选中状态交回应用绘制时，声明 `pub row: rui::Part<(String, bool)>`。应用提供一个组件和从数据到属性的转换：

```rust
let row = Part::new(TagRow::render, |(label, selected)| TagRow::Props { label, selected });
```

库在有稳定键的循环内使用，`data` 不是组件身份。相同片段可以在多行调用，每行分别挂载，不克隆现成的元素树。优先传生成的 `组件::render` 函数项，不要把不同渲染函数擦成同一函数指针类型来切换模板。

```rui
{#each props.items as item (item.id)}
    <Outlet part={props.row.clone()} data={(item.label, props.selected.contains(&item.id))}/>
{/each}
```

完整例子：[库组件](../tests/widget-lib/src/ChoiceList.rui) → [调用者](../tests/consumer/src/TagFilter.rui)。`Selection::toggle` 只计算下一份单选或多选请求，不修改原值；禁用、未知或重复的目标 ID 不触发请求。

**交互边界。**

- [TextEditor](../crates/rui/src/primitives/editor.rs) 使用受控字符串。每实例用一个 `EditorHandle`，State 方法返回 `self.editor.focus()` 或 `self.editor.inspect(State::done)` 的任务。检查返回 `Option<EditorStatus>`，含焦点、可编辑性、组词、UTF-8 字节选区和反向标记。换绑、禁用、卸载使旧句柄失效。见 [SearchFrame](../crates/rui-kit/src/forms/SearchFrame.rui)：把 `editor` 和 `preserve_focus` 传给清空用的 Surface，不绕过输入法组词保护。
- [Surface](../crates/rui/src/primitives/surface.rs) 把 `Appearance`、`Semantics`、标签、描述、集合位置与动作放在同一节点上。`Readable` 为截断文字保留全文。关联优先用容器语义和可访问名称：例如折叠标题的展开状态与同名 Region，或 FormField 的 `accessible_label`；不是任意 ID 之间的系统 aria-controls 引用。
- `Focus::request` 只请求本窗口有效目标，不能越过最上层模态框。焦点组导航会跳过没有实际挂载的插槽。给一组已知成员每次构建共享一个新的 `FocusGroup::new(axis, activate_on_move)`，用 `tab_stop` 指定停靠项；RadioGroup 移动即选择，Tabs 移动不提交。父级接收未知插槽时可用 `navigation` 和 `navigation_item`，见 Accordion。
- `Part::new` 使用渲染函数项的类型身份，不用数据地址。若使用类型擦除后的函数指针或同类型闭包在多个模板间选择，用 `Part::named("稳定模板名", render, map)` 显式区分。`map_input` 只改输入映射，不改变模板身份。循环还必须用唯一稳定的业务键。
- [Region](../crates/rui/src/primitives/region.rs) 填满父级。`onLayout` 首次和几何变化时报告窗口逻辑像素、缩放和裁剪后的 `visible: [x,y,width,height]`。`onPointer` 提供局部位置、按键、点击次数和修饰键；`pointer_routing` 区分阻止冒泡与阻止默认行为。需要越界捕获用 `onGesture`，经过 `threshold` 后才开始，Esc 或换缩放取消；单纯拖动不会增加 Tab 站点。`keys` 配合 `onKeystroke`、`modifiers` 和 `repeat`，只接收本节点聚焦且匹配的事件。见[组合示例](../tests/core/src/Interactions.rui)。
- `MountEffect::new(key, start)` 在绘制后启动，换键或卸载时释放返回的资源；同键不会更新捕获值。见[测量示例](../tests/core/src/Instrument.rui)。`ScrollRef` 弱绑定一个 Scroll，`visible()` 查看最近布局，`scroll_to`、`reveal` 返回任务；用 `keys` 为直接子项逐个提供唯一业务键，`horizontal` 切换为横向。绑定句柄时，重排保留首个可见项及其局部偏移（显式 reveal 优先）。嵌套同向滚动到边界后才交给外层。
- [Slider](../crates/rui-kit/src/forms/Slider.rui) 和 SplitPane 共享 Region 手势与调整动作；[Select](../crates/rui-kit/src/overlay/Select.rui) 在 Kit 内组合选择逻辑、浮层、滚动与行模板。Rui 不决定选择策略。
- `Portal` 按视口坐标浮放；`Dwell` 负责可撤销的悬停延时，`Floating` 负责浮放提示与通知。`Layer` 接收触发槽、打开状态、触发方式、对齐角、偏移和按键，关闭只发出请求。非手动浮层中 Tab / Shift-Tab 等父级接受关闭后再移动，拒绝时焦点留在浮层；多层嵌套先由最内层处理。需要约束焦点时用 `Modal`，标题与外观见 [Dialog](../crates/rui-kit/src/overlay/Dialog.rui)。

### 实例与更新

直接声明 `struct State` 启用本地状态，未使用 `#[rui::init]` 时需实现 `Default`。模板中的 `state` 是只读引用。无状态组件不创建状态实体。运行时以父实例路径与模板中的静态调用位置标识组件及可点击元素；同一组件在两处使用不会共享状态。GPUI 在连续渲染期间保留状态，每次重新传入当前的 Props 和插槽。

事件通过弱引用更新声明方的实例，方法结束后由 Rui 处理更新通知。重绘本身不执行事件，也不重建已挂载状态。`button` 默认不设居中、间距、颜色或尺寸；`disabled={true}` 会移除点击处理。`text` 是可包含内容的容器；`{expr}` 按 `ToString` 转换。裸文本沿用 Rust 词法，特殊标点或需要保留首尾空白时使用字符串字面量，例如 `<text>"你好，世界！"</text>`。

**直接读字段还是调方法？** 两者都不负责触发刷新：

- 已存储的值直接写 `{state.status}`。例如[加载按钮](../tests/consumer/src/widgets/Worker.rui)在事件中写入 `self.status`，异步完成后再写入 `state.status`。两次回调结束时 Rui 都会默认通知所属视图，无需手写 getter、`notify()` 或 `Store`。
- 根据其他数据计算的值可以写 `{state.status()}`。例如[笔记示例](../examples/notes/src/Notes.rui)根据待处理操作、草稿与已保存版本、条目数生成文案，不再单独维护一份可能过期的字符串。

通知发生在事件或有效任务回调结束时，不是 Rust 拦截了每次赋值。一次回调里多次写入不会逐个展示中间值。独立后台线程修改普通共享变量不会触发这个流程，持续推送可用 [Store](#共享状态与局部更新)。

### 自动局部文字更新

[AutoReadout](../tests/consumer/src/AutoReadout.rui) 用普通 `State` 写三个读数：

```jsx
<div class="w-[240px] flex flex-col">
    <text class="w-[200px] h-[32px] shrink-0">{state.count}</text>
    <text class="w-[200px] h-[32px] shrink-0">{state.reading()}</text>
    <text class="w-[200px] h-[32px] shrink-0">{state.status}</text>
</div>
```

事件中写 `self.count += 1`，只通知第一项。异步回调写入不同的 `status`，只通知第三项。第二项的方法是 `fn reading(&self) -> u32 { if self.right { self.b } else { self.a } }`。切换左右时，即使显示值相同不发通知，后续也会跟随新分支。无需改成 getter 或手写订阅。

这是编译器默认开启的优化，**不改变组件的写法要求**。当前仅处理能整体检查的内置 `div` 根组件：无显式 Props、导入或局部语句，State 至多 64 个整数、布尔或 String 字段。每个动态文字只有一个表达式，样式仅指定正像素宽高和 `shrink-0`（已知父宽时也支持 `w-full`）。支持直接字段、部分比较、短路和条件表达式，以及上述同文件无参二选一方法。不是按方法名或代码行数判断。

无法证明安全的布局、动态样式、普通外部函数、子组件、循环或插槽等会让整个组件沿用原通知路径。不要为命中优化而硬编码尺寸。布局、交互和窗口刷新仍可能触发额外构建。需要对照时，在 `build.rs` 中调用 `compiler.automatic_bindings(false)` 后再传给 `rui_build::build_with(&compiler)`。见[可见窗口对照](performance.md#自动文字绑定)。

### 投影视图与重组件复用

普通组件直接写 `{state.status}`，在事件方法里给 `self.status` 赋值即可。`status()` 只表示调用一个 Rust 方法，不是订阅语法。Rui 在事件和有效任务回调结束时检查是否需要通知，不会拦截每一行赋值。以下能力可分别使用：

**本地写入很多、界面不常变**：把模板所需的本地值放进可比较的快照。不必把后台数据、计数器等无关字段都暴露给模板。

```jsx
#[derive(Default)]
struct State { status: String, attempts: u32 }

impl State {
    fn retry(&mut self) {
        self.attempts += 1;
        self.status = "正在连接".into();
    }
}

#[derive(PartialEq)]
struct Screen { status: String }

#[rui::project]
fn screen(s: &State) -> Screen { Screen { status: s.status.clone() } }

fn Connection() -> View {
    return (
        <div>
            <text>{view.status.clone()}</text>
            <button onClick={State::retry}>重试</button>
        </div>
    );
}
```

首次挂载和每次正常提交都会调用投影；结果相同才省略这次实例通知，不会取消任务。模板和渲染局部语句只能从 `view: &Screen` 读取本地输入，`props` 仍独立传入。快照必须是拥有数据的不可变值，`PartialEq` 要覆盖文字、样式、行顺序、可访问性和回调捕获的目标等全部本地输入。两个项目同名，点击目标不同，也必须判为不同。不要在投影中读 Store、Context、时间或做 I/O。显式返回 `Update::Unchanged` 会跳过通知并丢弃旧投影。见[工作台表格和编辑对话框](../examples/workbench/src/DataDesk.rui)。

**计算本身昂贵**：在 State 中保存 `rui::Memo<K, V>`，用 `Memo::new(fn(&K) -> V)` 初始化。传给 `get(key)` 的键必须包含纯函数的全部实参。只保留最近一次的键和结果，命中时克隆结果；用 `clear()` 主动释放。它不订阅、不触发通知。大结果可用不可变共享快照，参考 [Notes 的搜索](../examples/notes/src/Notes.rui)。

**父组件经常更新、重子树输入稳定**：在子组件的 `Props` 上声明复用条件，例如 [ProjectionRows](../tests/consumer/src/ProjectionRows.rui)：

```rust
#[derive(Clone, PartialEq)]
#[rui::retained(height = props.height)]
pub struct Props {
    pub height: std::num::NonZeroU16,
    pub source: rui::Store<usize>,
    pub count: usize,
}
```

这会增加一个全宽、不收缩、高度在布局前已知的原生视图容器。固定高度仍可写 `#[rui::retained(height = 160)]`，无需额外字段。高度会变时，父组件先计算好逻辑像素数，再通过一个直接命名的 `NonZeroU16` 字段传入，见[进程表格](../examples/monitor/src/ProcessGrid.rui)。不接受方法、算式或条件编译的字段。高度变化时当帧重新布局，同一挂载位置保留子状态；不从上一帧猜测内容高度。父宽不确定、依赖换行测量或需要按内容自动撑高的区域仍走普通布局。

子组件可拥有自己的 State，内部可有循环；它不能消费一次性插槽。插槽仍可放在外围[投影组件](../tests/consumer/src/ProjectionBody.rui)中。Props 必须不可变且相等时交互行为相同；不要忽略回调变化。Store 按来源身份比较，内部通过 `select` 订阅。应复用同一个来源；每次渲染重新创建默认 Store 会让缓存失效。局部事件、订阅、布局和系统刷新仍可让子树重建。普通 Context 提供者、含嵌套保留边界的父级、Live 预览或读屏模式均保守重建。动态高度不参与下述纯按钮转发特例。详见[更新规则](reactivity-design.md)。

**键盘焦点**：为避免回放时重复登记 Tab 停靠点，只要边界内挂载了未禁用的单行或多行编辑器（含只读），父级刷新时该边界就会重建，不影响兄弟边界。条件分支移除编辑器后可再次复用。可参考[进程观察](../examples/monitor/src/Monitor.rui)，把筛选框放在外面，只给[表格区](../examples/monitor/src/ProcessGrid.rui)标注 `retained`。

**事件转发**：一般的 Callback 不能比较，不能通过手写 PartialEq 忽略它。唯一模板特例是编译器能证明的[纯按钮转发](../tests/consumer/src/ForwardAction.rui)：无 State 和局部变量，根为内置 button，直接把 on_click 交给 onClick。只需派生 Clone。父级即使复用绘制也会更新本次挂载的事件目标，禁用、标签或回调有无变化仍需重建。用 `cargo rui check --explain` 检查实际决定。复杂事件逻辑、可保存回调的组件请移除 retained 或拆出纯按钮，不要假设任意回调会自动换绑。

### 共享状态与局部更新

只在当前组件里使用的数据继续放在 `State`。多个窗口共享数据，或要从 Rust 工作线程推送最新值时，可以把 `rui::Store<T>` 放在 Props、State 或上下文里。下面的窗口只显示 CPU，更新内存数字本身不会触发它的重建：

```jsx
use rui::Store;

#[derive(Clone)]
pub struct Props {
    pub metrics: Store<(u32, u64)>,
}

fn Cpu() -> View {
    let cpu = props.metrics.select(|sample| sample.0);
    let label = format!("CPU {cpu}%");
    return (<text>{label}</text>);
}
```

在 Rust 入口创建 `let metrics = rui::Store::new((0_u32, 0_u64));`，将 `metrics.clone()` 传给各窗口，数据源调用 `metrics.set((37, 8192))`。克隆的是句柄，不复制数据。跨线程使用时数据须满足 `Send + Sync`；不要把 GPUI 对象送到后台。由应用负责停止数据源。

- `select` 返回普通 Rust 值，投影返回类型要求 `Clone + PartialEq + 'static`。投影是可重复执行的纯函数，只依赖输入快照与拥有的常量，不在里面读取其他 Store、做 I/O 或修改状态。多源数据分别调用 `select` 后再组合。优先选小值，再格式化显示。
- 依赖按同步构建中实际执行的 `select` 记录，可以放在普通 [.rs 函数](../tests/consumer/src/subscription.rs) 里。条件改变后重新收集，不再监听上一个分支。同一 Store 在一次根构建中给出同一快照，包括本轮延迟构建的保留视图。不同根和不同来源之间不保证事务一致性；索引和关联列表放到同一份快照。普通 Rust 字段读取、事件或后台线程中的读取不自动订阅；`snapshot()` 始终只读最新值。
- `set` 发布完整快照，允许合并中间值，不适合逐条必达的操作。隐藏期间暂停这一路的绘制唤醒，恢复后核对最新值。需要顺序和每条结果的请求继续使用事件和任务。
- 保留 `snapshot()` 返回的 `Arc<T>` 不会看到后续写入。没有读者持有强引用或弱引用时，运行时可以复用小值的存储；不要缓存裸地址来判断版本。如果业务需要知道采样次数，把序号放在快照里。
- 选择结果改变时通知读取它的最近保留视图或 Rui 根，不等于只执行一行模板。树、表格和虚拟列表在输入不变时可以跳过内容构建，无需额外容器。窗口强刷、尺寸改变或读屏模式仍可能要求重建。

未命中自动绑定的组件，返回 `()` 的事件方法继续通知本地视图。明确知道本地界面无需改变的处理方法或任务完成回调，可返回 `rui::Update::Unchanged`；同一个方法在真正改变本地显示状态时返回 `rui::Update::Changed`。它只省去本次实例通知，不会取消 Store 推送、其他组件的通知或 GPUI 点击反馈。见[可运行的双窗口用例](performance.md#双窗口字段订阅)。

## 受控输入、条件与列表

`src/Names.rui`：

```jsx
#[derive(Default)]
struct State { names: [String; 2] }

impl State {
    fn rename(&mut self, id: usize, value: String) {
        self.names[id] = value;
    }
}

fn Names() -> View {
    let order = [1usize, 0];
    return (
        <div class="flex flex-col gap-3 p-4">
            {#each order as id (id)}
                <input value={state.names[id]} placeholder="名称" onInput={State::rename(id)} />
            {/each}
            {#if state.names[0].is_empty()}
                <text>等待填写</text>
            {:else}
                <text>{state.names[0]}</text>
            {/if}
        </div>
    );
}
```

- `readonly` 保留编辑器焦点、选择和复制，`disabled` 移除焦点和编辑入口。两者均不响应用户改写或提交，仍可由父组件更新值；同时设置时以禁用为准。锁定期间不保留撤销历史。切换到锁定状态时若正处于预编辑，会取消预编辑并恢复最新模型。
- `textarea` 使用相同的受控同步、选择和预编辑保护。保留 LF 和制表符，回车与 CRLF 转为 LF。普通 Enter 不提交，组合键可触发可选 `onSubmit`。需要设定有限高度，也可用 Kit 的 `TextArea`。
- `input` 需要 `value` 和 `onInput: Callback<String>`；`placeholder` 和 `onSubmit: Callback<()>` 可选。`onInput` 必须把新值写回模型，否则下次渲染会恢复模型值。单行显示会移除模型中的回车、换行和制表符，但不因规范化主动回写模型。复用原生编辑器，不在每帧重设相同文本；组合输入期间推迟外部更改。系统 IME 候选框和取消组合边界仍需实机验证。
- `State::rename(id)` 在渲染时保存参数快照，触发时才调用 `rename`，把事件数据放在最后一个参数。最多 8 个捕获值，需要可克隆并满足 `'static`。传入借用行时请用 `row.id` 或 `*id` 等拥有所有权的值。不要在模板里直接修改 `state`。
- `{#key state.session}…{/key}` 为单段子树指定身份。键只求值一次，同键保留编辑器并同步新属性，换键时使用新实例，不添加布局容器。键与 `each` 采用相同的编码规则。打开另一条记录或同 ID 重开时分配新会话编号。不要用每次输入都会改变的文本或修订号作键。对已经构建的插槽，在声明方包住内容或组件调用。
- `#key` 不保证操作系统已结束组词。macOS 上已复现跨记录串写。编辑目标切换前先确认或取消组词，再处理旧草稿，输入和提交仍需校验会话。详见[风险与待验证的交接方案](authoring-design.md#切换前结束原生编辑)。
- `each` 要求稳定的业务键，同一循环内按 `ToString` 后的结果判重。重复键会显示诊断并跳过整组挂载。示例中 `id` 为固定的业务编号，不是可变的显示位置。重排保持实例、焦点和光标；移除一帧后重新插入视为新实例。循环变量不能是 `state`、`props` 或以 `__` 开头的名字。不能在循环内重复消费插槽。
- `{#each}` 每次渲染会枚举当前列表。大数据集可选用 [VirtualList 或 Table](data.md)。参见[列表测试组件](../tests/consumer/src/List.rui)、[焦点测试组件](../tests/consumer/src/Focus.rui)及[载荷与捕获示例](../tests/consumer/src/Extensions.rui)。

## 渲染上下文

对值语义的不可变主题，可显式使用 `{#provide_eq theme}...{/provide_eq}` 或 `rui::provide_eq(theme, || ...)`。类型还须实现 PartialEq，且相等必须表示包括交互在内的行为等价。比较完整有序提供栈，不以指针相同为依据。引用内部可变值、身份敏感或需逐次换绑时用普通 provide。

`{#provide expression}...{/provide}` 在一个元素的子节点中提供有类型的值。表达式每次渲染求值一次，值须拥有所有权并满足 `'static`。不要直接从 `&State` 移出非 Copy 值，可用 `.clone()`。块不产生布局节点，不改变组件身份。模板与原生组件可在构造时使用 `rui::context::<T>()` 获得最近的 `Option<Rc<T>>`，Rust 代码可用 `rui::provide(value, || ...)` 建立相同作用域。

- 子树可以覆盖同类型的值，不同类型互不影响。离开块、发生展开或进入另一个根渲染时恢复或隔离；这不是跨线程共享的状态仓库，也不建立额外的响应式订阅。
- 它只作用于同步构造，延迟事件、任务和后续绘制需要事先捕获值。插槽在声明方构造，接收方再包裹 `<slot />` 不能重新着色。请把块放在调用组件的外层。
- 块体生成一个 `FnOnce` 闭包；块内 Rust 表达式的 `return` 只退出该闭包。循环内的插槽限制和单次消费规则照常生效。

实际用法见[组件库主题](kit.md#主题和工作台)。

## 异步任务

事件方法可返回 `()`、`rui::Update` 或 `rui::Task<Self>`。例如 `load` 返回拥有数据的 `Send + 'static` Future 时：

```rust
fn reload(&mut self) -> rui::Task<Self> {
    rui::Task::<Self>::run("load", load(), |state, result| state.data = result)
}
fn cancel(&mut self) -> rui::Task<Self> {
    rui::Task::cancel("load")
}
```

任务名只在当前实例内有效。后台执行 Future，结果在 UI 线程应用，回写前检查所有者和任务代次。回调可返回 `()`、`rui::Update` 或后续 `Task<Self>`；先移除旧槽，再启动新任务，也可安全复用同一任务名。替换同名任务、显式取消或卸载会使旧结果失效；这不会撤销已发送的请求或其他外部副作用。需要特定异步运行时的库仍需自行接入。见[可运行的任务组件](../tests/consumer/src/widgets/Worker.rui)。

## 样式

| 属性族 | 例子与约束 |
| --- | --- |
| 布局 | `block`、`hidden`、`flex`、`flex-col`、`flex-1`、`grow-2`、`items-center`、`justify-between` 等。方向、对齐不隐式开启 Flex。 |
| 网格 | `grid grid-cols-3 grid-rows-2 gap-2`。先用 `grid` 开启网格。行列数和 `col-span-N`、`row-span-N` 为 1–1024，也有 `col-span-full`、`row-span-full`。网格线 `col-start-N`、`col-end-N`、`row-start-N`、`row-end-N` 为 1–1025，或用 `auto` 替换 N。 |
| 定位 | `relative`、`absolute`；`inset`、`top`、`right`、`bottom`、`left` 后接尺寸值，如 `inset-0`、`top-auto`、`right-2`、`-left-1/2`、`top-[-8px]`。内联同名字段接受有限有符号逻辑像素，如 `style={{ left: -6 }}`。 |
| 裁剪 | `overflow-hidden`、`overflow-x-hidden`、`overflow-y-hidden` 调用 GPUI 原生方法。GPUI 0.3.0 的单轴隐藏也可能裁剪另一轴；不是 CSS 的单轴可见性保证。`<scroll>` 仍由控件开启垂直滚动。 |
| 文本溢出 | `truncate` 组合裁剪、禁止换行和末尾省略；`text-ellipsis`、`text-ellipsis-start`、`text-ellipsis-middle` 分别保留前段、后段和两端。`line-clamp-N` 限制行数并裁剪（1–65535），需省略号时另加 `text-ellipsis`。 |
| 文本排列 | `whitespace-normal`、`whitespace-nowrap`；`text-left`、`text-center`、`text-right` 对齐文本，不改变子控件的 Flex 对齐。 |
| 阴影 | `shadow-2xs`、`shadow-xs`、`shadow-sm`、`shadow-md`、`shadow-lg`、`shadow-xl`、`shadow-2xl` 直接用 GPUI 预设；`shadow-none` 清空已有阴影。没有无后缀的 `shadow`。 |
| 间距 | `p-3.5`、`px-7`、`mt-auto`、`gap-y-2`；非负裸数 n 为 n/4 rem，显式长度如 `p-[9px]`、`gap-[1.2rem]`。 |
| 尺寸 | `size-full`、`w-1/2`、`min-w-[120px]`、`max-h-[75%]`；尺寸裸数使用间距比例。 |
| 字体与颜色 | `text-lg`、`text-[18px]`、`font-550`、`rounded-lg`、`bg-[#6244db]`、`text-[#ffffff]`。颜色为六位 RGB。字号和圆角裸数为 px。 |
| 动态 class | `class={["p-4", state.classes(), "px-2"]}`。静态字面量在构建时校验，动态字符串逐次解析；无效动态项输出诊断并跳过。 |
| 条件样式 | 样式表达式、class 数组项及内联声明不接受 `#[cfg]` 等外层属性。可在普通 Rust 局部语句中按条件绑定变量，再将变量传入样式。 |
| 边框 | `border` 为 1px，`border-0`、`border-2`、`border-[1.5px]`、`border-[0.1rem]` 设置四边宽度。配合 `border-[#6244db]` 设置颜色；只设宽度不保证可见。 |
| 内联长度 | `style={{ width: 80, font_size: state.size, border_width: 2 }}`。尺寸、间距、字号、边框宽度和圆角等使用非负逻辑像素。 |
| 内联颜色 | `style={{ background_color: 0xffffff, text_color: 0x202338, border_color: state.accent }}`。三者都要求 `u32` 的 `0xRRGGBB`；超出 24 位会报告并跳过该声明。 |
| 光标 | `cursor-pointer`、`cursor-default`、`cursor-text`、`cursor-not-allowed`。只更换指针，不改变点击行为。 |
| [动画](motion.md) | `transition-colors`、`transition-opacity`、`transition-transform`、`transition-all`；支持 `duration-200`、`delay-75`、`ease-[cubic-bezier(0.22,1,0.36,1)]`、`spring-smooth` 和 `animate-*`。内联 `translate_x` / `translate_y` 为有符号逻辑像素，`opacity` 为 0 到 1。延迟卸载用 `{#presence fade = state.open}…{/presence}`。 |
| 透明度 | `opacity-0` 到 `opacity-100`，可用小数，如 `opacity-37.5`。 |
| 按钮状态 | 仅内置 `button`：`hover:`、`active:`、`focus-visible:`、`disabled:`，只配合 `bg-[#RRGGBB]`、`text-[#RRGGBB]`、`border-[#RRGGBB]`、`opacity-N`。 |

基础类从左到右，内联声明最后应用，与模板属性顺序无关。`p-4 px-2` 只覆盖左右内边距；`inset-0 left-2` 只把左偏移改为 `0.5rem`。`col-span-*` 和 `row-span-*` 会重设该轴的起止位置，后写 `start` 或 `end` 只改一端。完整内置语义见[共享规则](../crates/rui-style/src/lib.rs)，并非完整 Tailwind CSS 实现。

例如文件列表可用同一网格对齐名称、修改日期和大小。文件名从中间省略，保留扩展名；底部路径占满整行：

```rust
fn FileGrid() -> View {
    return (
        <div class="grid grid-cols-4 items-center w-[460px] gap-y-[6px] text-[13px]">
            <text class="col-span-2 min-w-0 truncate text-ellipsis-middle">"window_interaction_controller.rs"</text>
            <text>"今天 10:42"</text>
            <text class="text-right">"12 KB"</text>
            <text class="col-span-2 min-w-0 truncate text-ellipsis-middle">"WorkspaceNavigationPanel.rui"</text>
            <text>"昨天 16:08"</text>
            <text class="text-right">"8 KB"</text>
            <div class="col-span-full h-px bg-[#d5d5d7]"/>
            <text class="col-span-full truncate text-ellipsis-start text-[12px] text-[#606064]">"/workspace/desktop-client/src/components"</text>
        </div>
    );
}
```

省略需要可用宽度受限；在 Flex 中，必要时给可收缩项设置 `min-w-0`。单行省略方向写在 `truncate` **之后**，否则它会恢复末尾省略。多行使用正常换行，不与 `truncate` 组合。可参考[带点击和裁剪的网格](../tests/consumer/src/GridLayout.rui)。

**升级提示**：这些内置名称对别名和原生 utility 同样保留。若项目原先注册了同名规则（如 `shadow-sm`），请删除等价注册或给自定义类加项目前缀；构建器会报告冲突，不会静默改变效果。

按钮先应用基础类和内联样式，再应用当前状态。同一状态同一属性后写覆盖前写；普通状态同时满足时，优先级从低到高为键盘焦点、悬停、按下。选择过渡的悬停通道并入动画基础值，焦点和按下可即时覆盖。禁用只用禁用样式，不触发点击。例如 `class="hover:bg-[#334455] active:bg-[#556677] disabled:opacity-50" style={{ background_color: 0x112233 }}` 在移出后恢复内联底色。边框颜色不自动增加边框宽度。

有回调的普通按钮默认有手型、悬停和按下透明度反馈及键盘焦点环，不改变布局。原生 `fn(Div) -> Div` 变换自行管理交互视觉，不能再混用按钮状态类。静态冲突在构建时报错；动态冲突跳过状态类并输出表达式位置。

### 原生组件与保留边界

原生虚拟宿主可以通过 `scope.click_guard()` 把窗口手势校验带到延迟构建的单元格。可聚焦的表头使用守卫的 `paired_click`；只接受指针的行可在原生点击监听器里调用 `accepts_pointer(event, cx)`，仍需由宿主保证命中、业务键及禁用时旧按压失效。

原生组件可用 `scope.paired_click(node, |window, cx| { … })` 接入 Rui 的窗口级点击配对。传入用 `div().id(scope.click_id(site))` 创建的节点，自行设置按钮角色、辅助名称和 Tab 顺序，返回值直接作为子元素。不要再叠加未受保护的 `.on_click()`。按下后缩放变化会取消本次鼠标配对，不会移走键盘焦点。这个接口不会禁用 GPUI 的原生按下反馈或全窗绘制。示例见 [Surface](../crates/rui/src/primitives/surface.rs)，由 [SearchFrame](../crates/rui-kit/src/forms/SearchFrame.rui) 调用。

`scope.native_slot(site, init, sync)` 使用和 `native_state` 一样的站点，返回 `(Entity<T>, R)`。首次通过 `init(window, cx)` 创建；每次**真实构建**执行 `sync(&mut T) -> R`，回放时不执行。同步只根据声明输入和该槽计算，不自动发通知，不能用来安排必须每帧发生的副作用。事件或异步更新实体后用 GPUI 的 `cx.notify()`。不同用途使用不同的站点。

`scope.scale_factor()` 读取窗口缩放，缩放变化使边界重新构建。任意 `scope.with_context` 无法推断依赖，会使所属模板边界在下次声明时真实构建；需要访问窗口时仍应使用它。隐藏保留已挂载的业务实例，不保证续接焦点、输入法预编辑或按压。删除或换键后不再复用旧槽。
