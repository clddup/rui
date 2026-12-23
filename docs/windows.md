# 在事件中打开窗口

用 `Window::try_run` 或 `Application::try_run` 启动一次应用。运行中要打开另一个独立窗口，从 `.rui` 的事件方法返回 `Window::open` 或 `open_with` 创建的 `rui::Task<Self>`；不要再启动事件循环。以下 `src/Launcher.rui` 假设 `crate::Editor::Props` 有 `guard: rui::CloseGuard` 字段，且实现了 `Clone`。

```jsx
use rui::{CloseGuard, Task, Window, WindowHandle};
use std::io::{self, ErrorKind};

#[derive(Default)]
struct State {
    editor: Option<WindowHandle>,
    opening: bool,
    error: Option<String>,
}

impl State {
    fn show_editor(&mut self) -> Task<Self> {
        if let Some(handle) = &self.editor {
            return handle.focus(Self::focused);
        }
        if self.opening {
            return ().into();
        }
        self.opening = true;
        let guard = CloseGuard::default();
        Window::new("编辑器").size(900., 640.).close_guard(guard.clone())
            .open_with(crate::Editor::render, crate::Editor::Props { guard }, Self::opened)
    }

    fn opened(&mut self, result: io::Result<WindowHandle>) {
        self.opening = false;
        self.error = result.as_ref().err().map(ToString::to_string);
        self.editor = result.ok();
    }

    fn focused(&mut self, result: io::Result<()>) {
        if matches!(&result, Err(e) if e.kind() == ErrorKind::NotFound) {
            self.editor = None; // 已从系统标题栏关闭，下次点击重新打开
        }
        self.error = result.err().map(|e| e.to_string());
    }

    fn close_editor(&mut self) -> Task<Self> {
        let Some(handle) = &self.editor else { return ().into() };
        handle.close(|state: &mut Self, result| {
            if result.is_ok() {
                state.editor = None;
            }
            state.focused(result);
        })
    }
}

fn Launcher() -> View {
    let label = if state.editor.is_some() { "聚焦编辑器" } else { "打开编辑器" };
    return (
        <div class="flex flex-col gap-3">
            <button disabled={state.opening} onClick={State::show_editor}>{label}</button>
            <button disabled={state.editor.is_none()} onClick={State::close_editor}>关闭编辑器</button>
            {#if let Some(message) = &state.error}
                <text>{message}</text>
            {/if}
        </div>
    );
}
```

- 根属性实现了 `Default` 时，可以直接返回 `Window::new("编辑器").open(crate::Editor::render, Self::opened)`。`open_with` 每帧克隆传入的属性，可包含 `Rc`，不要求 `Send`。两种方式都沿用启动窗口的挂载、标题、尺寸和最小尺寸设置；尺寸必须是有限正数，否则回调收到 `InvalidInput`，不创建窗口。
- 开窗和显式句柄操作都是独立请求，由应用在前台执行，不占 `Task::run` 的命名槽，也不受 `Task::cancel(name)` 影响。回调在原事件结束后更新发起组件状态并触发重绘。如果组件已经卸载，已提交的这些操作仍执行，只跳过回写。只构造、不返回任务不会执行操作。
- `WindowHandle` 可克隆，不持有窗口所有权。`focus` 请求系统激活窗口，不保证系统一定授予焦点。关闭后的句柄调用 `focus` 或 `close` 会收到 `NotFound`。在编辑器里用 `guard.set_blocked(dirty || saving)` 同步未保存状态；标题栏关闭和 `handle.close` 都检查同一份开关，后者被拒绝时返回 `PermissionDenied`，窗口和句柄仍可用。强退、崩溃和进程退出不受此保护。
- Rui 启动的应用在启动成功、所有窗口已关闭且没有待完成的开窗请求时退出。即使最后一个窗口在发起开窗后立即关闭，应用也会等开窗结果；若失败或请求被丢弃且没有其他窗口，仍会退出。嵌入已有 GPUI 应用时，退出策略由宿主负责。

## 标题栏与原生窗口操作

默认请求系统标题栏。Wayland 合成器不支持服务端装饰时，可能退回客户端装饰。macOS 上可让内容延伸到标题栏下方，保留系统按钮、关闭保护和原生拖拽。布局时请为按钮和拖拽区域留白，系统不再绘制标题文字。

```rust
let window = Window::new("编辑器");
#[cfg(target_os = "macos")]
let window = window.transparent_titlebar(Some((12., 10.)));
```

`transparent_titlebar(None)` 沿用系统按钮位置；`Some((x, y))` 指定第一颗按钮左上角距窗口左、上边缘的逻辑像素，两个值都必须是非负有限数，否则返回 `InvalidInput`。其他平台显式请求透明标题栏会返回 `Unsupported`。启动时 `try_run` 在进入事件循环前检查；动态开窗通过 `open` / `open_with` 回调报告错误，不创建窗口。

从事件方法返回 `Window::toggle_fullscreen(callback)` 切换发起组件所属窗口的全屏状态，不受焦点变化影响；用 `handle.toggle_fullscreen(callback)` 指定窗口。两者也支持 `minimize`（最小化）和 `zoom`（原生缩放）。Windows 的 `zoom` 只请求最大化，不能把它当作跨平台的最大化与还原切换。

回调接收 `io::Result<()>`，句柄失效时收到 `NotFound`。`Ok(())` 只表示已提交请求，不表示系统已完成操作；需要确认全屏状态时稍后读取快照。

## 原窗口与跨窗口回传

`Window::snapshot(callback)` 读取发起组件所属窗口的 `WindowState`，包括视口逻辑宽高 `width`、`height`、缩放 `scale_factor`、是否激活 `active`、全屏 `fullscreen` 和最大化 `maximized`。这是一次快照，不是实时订阅。`Window::set_title(title, callback)` 请求更改同一窗口标题。两者都返回任务，回调分别接收 `io::Result<WindowState>` 和 `io::Result<()>`。任务启动前组件已卸载则跳过；等待期间切换焦点不会把结果交给另一个窗口。显式操作其他窗口时用 `handle.snapshot` 或 `handle.set_title`。

用 `Task::with_callback` 创建绑定当前组件的回调，经 `open_with` 传入子窗口的根属性。子窗口从事件返回 `reply.send(value)`，父组件的接收方法可继续返回任务。没有全局广播，父组件卸载后消息会被忽略。若只有父组件能解除子窗口的关闭保护，父组件释放时也要解除，避免子窗口无法关闭。参见[启动者](../xtask/fixtures/WindowDesk.rui)、[子窗口](../xtask/fixtures/Inbox.rui)和[仓库外验收](../xtask/fixtures/acceptance.rs)。

## macOS 状态栏（系统托盘）

需要让用户隐藏文档后从菜单栏找回窗口时，给应用添加一个文本状态项。它独立于应用菜单，不必在模板里写原生代码。

```rust
use rui::{Application, Tray, Window};

let mut app = Application::new();
if Tray::supported() {
    app = app.tray(Tray::new("片段库").labels("显示片段库", "隐藏片段库", "退出片段库"));
}
app.window(Window::new("编辑器"), Editor::render).try_run()?;
```

- `Tray::supported()` 只表示当前编译目标具备后端，不保证桌面有足够空间显示状态项。非 macOS 显式配置有效状态项会返回 `Unsupported`。应用须在 macOS 主线程启动。标题和三个标签不能是空白或包含控制字符；不传 `labels` 时默认使用 Show、Hide、Quit。
- 隐藏保留所有窗口、草稿和任务。显示或收到系统重开事件时，优先请求激活上次活动的窗口；目标已关闭则尝试其余窗口，不重建文档、不模拟按键。窗口实际激活和焦点由系统决定。
- 从状态栏退出时，即使没有应用菜单，也会检查所有窗口的 `CloseGuard`，包括运行中打开的窗口。有文档阻止退出时请求显示该窗口。启动中、有待完成开窗或已请求退出时，不重复发起退出。
- 这不是无窗口常驻模式。仍需至少一个启动窗口；真正关闭最后一个窗口且没有待处理的开窗请求时，应用退出。当前不提供关闭转隐藏、自定义图标或自定义托盘命令。

**实机复核**：使用[片段库](../examples/notes/src/main.rs)打开两份临时文档。在第二份中输入草稿，分别通过状态栏和应用菜单隐藏，从状态栏和 Dock 恢复，检查原焦点和继续输入；切到第一份后隐藏并请求退出，确认第二份未保存文档可见。另测最小化、系统弹窗、连续隐藏恢复、保存后退出及最后窗口关闭，核对进程和状态项都消失。自动化测试不替代这些系统交互。

## 原生应用菜单

在 `Menu::supported()` 为真时调用 `Application::menus`，用 `Menu::new(label).items([...])` 组装菜单。第一组为应用菜单，`MenuItem::hide` 隐藏应用但保留所有窗口，`MenuItem::quit` 在启动完成且没有待开窗口时检查所有窗口的关闭保护；若有阻止项，请求激活相应窗口，而不是退出。应用菜单与可选的状态栏共用退出检查，不拦截系统强退。仅设置应用菜单不会创建状态栏入口。当前只在 macOS 开放，其他平台显式设置非空菜单时 `try_run` 返回 `Unsupported`。

`MenuItem::command(label, Command::Save)` 等命令项沿活动窗口焦点路径，复用容器的 `commands` 与 `onCommand`。首次聚焦前，只有窗口根视图沿组件返回链直接返回的命令容器可以接收菜单命令；不会自动选中第一个嵌套区域或插槽。实际聚焦后，优先使用焦点路径上最近的匹配处理器。手写原生组件委托整个返回视图时用 `scope.returned`；嵌套节点用 `scope.child`。还可放置 `separator()` 和 `submenu(menu)`。未启用的命令不会注册监听。模态和输入法预编辑期间会阻止执行，但系统菜单不保证立即灰显。不会模拟按键，也不会安装全局快捷键。完整用例见[片段库入口](../examples/notes/src/main.rs)。
