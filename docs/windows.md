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
- Rui 启动的应用默认在启动成功、所有窗口已关闭且没有待完成的开窗请求时退出。例外见[关闭、隐藏与常驻](#关闭隐藏与常驻)。即使最后一个窗口在发起开窗后立即关闭，应用也会等开窗结果；若失败或请求被丢弃且没有其他窗口，仍会退出。嵌入已有 GPUI 应用时，退出策略由宿主负责。

## 标题栏与原生窗口操作

Windows 上用 `Window::new("应用名").custom_titlebar()` 将标题栏交给应用绘制。在窗口根布局顶部放置 [Rui Kit 的 TitleBar](../crates/rui-kit/src/title_bar.rs)。它提供原生拖动、最小化、最大化和关闭命中区域。用 `leading` 插槽显示不可交互的图标和名称，默认插槽放居中内容，`actions` 插槽放自定义按钮。置顶按钮可以通过 `Window::set_always_on_top(pinned, apply)` 请求当前窗口置顶，回调收到 `io::Result<()>` 后再更新状态。

空间充足时，中间内容相对整个窗口居中。缩窄时先让出左侧空间，再裁剪放不下的内容，系统按钮贴右排列。三个按钮各宽 46 逻辑像素，总宽不足 138 时优先显示最右侧的关闭按钮。裁剪不会自动移除键盘焦点或无障碍节点；请为必要操作预留空间，不要把标题栏放进手动缓存绘制的子树。

例如左侧图标和名称宽 80、搜索框宽 240、操作按钮宽 44，要让搜索框始终居中，至少需 `240 + 2 × max(80, 44 + 138) = 604` 逻辑像素（不含额外间距）。可用 `Window::new("应用名").min_size(604., 300.).custom_titlebar()` 限制窗口尺寸。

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
if Tray::supports_hiding() {
    app = app.optional_tray(Tray::new("片段库").labels("显示片段库", "隐藏片段库", "退出片段库"));
}
app.window(Window::new("编辑器"), Editor::render).try_run()?;
```

`Tray::supported()` 只表示当前目标编译了后端，不保证系统宿主在线或图标可见。macOS 须在主线程启动。`labels` 包含隐藏命令，跨平台使用前检查 `Tray::supports_hiding()`。也可以从 `src/main.rs` 传入独立的正方形 PNG：

```rust
use rui::{Application, Menu, MenuItem, Tray, Window};

let new = MenuItem::action("新建窗口", "new");
let mut app = Application::new().assets(rui::assets!()?)
    .on_action(|id, desktop| {
        if id == "new" {
            desktop.open(Window::new("新文档"), Editor::render);
        }
    });
if Menu::supported() {
    app = app.menus([
        Menu::new("编辑器").items([MenuItem::quit("退出")]),
        Menu::new("文件").items([new.clone()]),
    ]).dock_menu([new.clone()]);
}
if Tray::supported() {
    let tray = Tray::new("").icon(include_bytes!("../resources/tray.png"))
        .template(true).tooltip("编辑器")
        .menu([MenuItem::show("显示"), new, MenuItem::separator(), MenuItem::quit("退出")]);
    app = app.tray(tray).hide_on_last_close(Tray::supports_hiding());
}
app.window(Window::new("编辑器"), Editor::render).try_run()?;
```

- macOS 的 `template(true)` 用透明度作为单色蒙版，让系统适配菜单栏。要保留原色可省略。Windows 和 Linux 直接使用 PNG 颜色，纯黑图标在深色面板上可能看不清。跨平台共用时可参考工作台的[蓝色透明图标](../examples/workbench/resources/tray.png)。只有传入图标才能省略文字。标题、提示、标签和动作 ID 均使用非空单行文本。
- `Tray::new` 默认包含显示和退出；支持隐藏的平台还包含隐藏。`labels` 替换默认文案，`menu` 替换整个菜单。托盘不能使用依赖焦点的 `MenuItem::command`。从应用动作调用 `desktop.request_tray(next, |result, desktop| …)`，或从组件事件返回 `next.update(|state, result| …)` 任务。二者都只能替换已安装的托盘，校验或解码失败保留旧项。以回调结果为准，不把提交视为已生效。组件卸载不撤销已提交的更新，但不再回调原组件；应用退出后不再调用应用回调。见[动态勾选示例](../examples/workbench/src/main.rs)。

### Windows 和 Linux 托盘

普通客户端建议用 `app.optional_tray(tray)`：没有编译后端或系统安装失败时仍打开窗口，非法配置和坏图标仍会报错。需要关闭转隐藏、后台常驻的应用必须使用 `app.tray(tray)`。`desktop.tray_status()` 或组件任务 `Tray::status(|state, status| …)` 查询当前状态，`Ready` 不表示图标一定在可见区域。

- Windows 使用系统通知区域和原生弹出菜单。推荐提供正方形 PNG；省略时回退到 EXE 或系统图标。标题不是 macOS 式常显文字。只有托盘可用且菜单可达 Show 和 Quit 才能隐藏；`desktop.try_hide()` 可检查错误。Explorer 重启后尝试重新注册，失联时撤销关闭转隐藏和常驻，恢复 Rui 隐藏的窗口或重建根窗口。系统决定最终前台焦点。
- Windows 的异步更新按提交顺序派发，最多 8 个请求（含 1 个正在执行的请求）。队列满时回调收到 `WouldBlock`，不自动重试。每次派发前重新检查隐藏和常驻条件；移除恢复入口的更新在途时不接受新隐藏。单个请求派发后最多等待回执 2 秒，不含排队时间；超时按托盘失联处理，当前请求返回 `TimedOut`，其余排队请求返回 `BrokenPipe`，迟到的回执不能恢复旧托盘。
- Windows 兼容接口 `desktop.set_tray(next)` 仍会**阻塞前台**等待系统回执（最多 2 秒），异步队列忙时返回 `WouldBlock`，不可插队。独立的启动握手等待上限为 2 秒，退出时等待线程清理上限为 100 毫秒；这些是等待预算，不是界面响应时间的实测值。
- Linux 在应用对 `rui` 的依赖上启用 `features = ["linux-tray"]`，工作区可执行 `cargo run -p rui-workbench --features rui/linux-tray`。后端使用 StatusNotifierItem 和 DBusMenu。无 `linux-tray` 时不编译 ksni。`Tray::new` 默认只有显示、分隔线、退出。Wayland 不允许可靠地隐藏并恢复窗口，因此明确拒绝 Hide、`labels`、关闭转隐藏和常驻，不以最小化代替。
- Linux 注册异步进行，更新成功代表已接受本地内容。`Connecting`、`NoBus`、`NoWatcher`、`NoHost`、`Unavailable` 分别表示连接中、无会话总线、无监听服务、无显示宿主和后端故障；恢复时重新注册最新内容。没有托盘时窗口仍可正常关闭退出。`NotInstalled` 表示未安装 Rui 托盘。

### 关闭、隐藏与常驻

- **默认**：隐藏保留窗口、草稿和任务；真正关闭最后一个窗口且没有待开的窗口时退出。添加托盘不会改变此策略。显示或系统重开优先恢复上次活动的存活窗口，焦点最终由系统决定。
- **保留原窗口**：`hide_on_last_close(true)` 将最后一个窗口的原生关闭请求转为隐藏，先检查 `CloseGuard`。不改变 `WindowHandle::close` 的显式关闭语义。
- **允许零窗口**：用 `resident_window(window, Editor::render)` 代替该根的 `window`，启动时打开一次。窗口全关后进程和托盘仍在，Show 或 Dock 重开会新建根组件。要保留业务数据，用 `resident_window_with` 传可克隆的共享状态，不依赖已销毁的组件。两种策略可以组合。
- 隐藏关窗或常驻都要求托盘有可用的 `show` 和 `quit` 项，更新时也检查；禁用子菜单里的动作不算。退出会检查所有存活窗口的 `CloseGuard`，包括运行时打开的窗口。有文档阻止退出时请求显示该窗口。启动中、还有待开的窗口或已请求退出时，不重复发起退出。不拦截系统强退。

**实机复核**：使用[片段库](../examples/notes/src/main.rs)打开两份临时文档。在第二份中输入草稿，分别通过状态栏和应用菜单隐藏，从状态栏和 Dock 恢复，检查原焦点和继续输入；切到第一份后隐藏并请求退出，确认第二份未保存文档可见。另测最小化、系统弹窗、连续隐藏恢复、保存后退出及最后窗口关闭，核对进程和状态项都消失。自动化测试不替代这些系统交互。

## 系统通知

通知不同于要求用户确认的窗口弹窗。默认不注册系统服务。先在[应用配置](tooling.md#应用名称与图标)的 `Rui.toml` 中填写 `app.identifier`（通知使用的标识符至多 128 字节），再在入口显式启用。`app_identity!()` 在编译期读取当前应用的身份，名称缺省时取包名；macOS 打包时以本次 `bundle` 的显示名称和标识符为准。

```rust
rui::Application::new()
    .notifications(rui::app_identity!())
    .on_notification(|tag, action, desktop| {
        if tag == "export" && matches!(action, None | Some("open")) {
            desktop.show();
        }
    })
    .window(rui::Window::new("导出"), App::render)
    .try_run()
```

组件事件可以返回下面的任务；第三方控件不需要接触系统 API：

```rust
fn exported(&mut self) -> rui::Task<Self> {
    rui::Notification::new("export", "导出完成")
        .body("报告已保存到下载目录")
        .action("查看", "open")
        .show(|_, result| {
            if let Err(error) = result { eprintln!("提交失败：{error}"); }
        })
}
```

- `Notification::dismiss(tag, callback)` 请求撤回。应用动作里可以直接 `desktop.notify(notification)` 或 `desktop.dismiss_notification(tag)`。成功只表示已提交给 GPUI，**不是授权、送达或撤回回执**。不要依赖通知完成关键业务。
- 标签、标题、按钮文案和按钮 ID 须为非空单行。最多四个按钮，ID 不重复，建议使用稳定的按钮组合。只发送无按钮通知可以不注册回调。点击正文回传 `None`，按钮回传 `Some(id)`。外部响应需核对标签和允许的 ID，不会自动触发同名菜单动作。仅处理应用启动完成至请求退出之间的响应，不保证冷启动点击恢复。
- macOS 从实际启动的 `.app` 读取通知身份。请先用 [`cargo rui bundle`](tooling.md#macos) 打包，再打开生成的 `.app`。只配置清单或运行 `cargo run`、`cargo rui dev` 不会创建这个身份。缺少主应用包标识时，发送和撤回均返回 `Unsupported`，不弹出授权框。首次发送时，系统可能请求授权；如果允许后没有看到首条通知，请再次发送，并检查系统设置中的通知权限、通知中心和专注模式。
- Windows 未打包程序首次发送可能由 GPUI 在当前用户的注册表登记应用 ID。Linux 需要桌面通知服务，当前后端不执行撤回。同标签替换、可见按钮和实际焦点取决于平台；Windows 隐藏需要可恢复的托盘，Linux 不支持应用级隐藏。

## 全局快捷键

文档保存、打开等只走焦点命令。需要在应用失焦后唤起窗口时，给 `Application` 注册 `on_action`，在用户主动开启功能时返回任务，例如：

```rust
#[derive(Default)]
struct Preferences {
    shortcut: Option<rui::ShortcutHandle>,
}

impl Preferences {
    fn enable(&mut self) -> rui::Task<Self> {
        rui::GlobalShortcut::new("ctrl-alt-k", "quick-open")
            .description("打开快速面板")
            .register(|state: &mut Self, result| match result {
                Ok(handle) => state.shortcut = Some(handle),
                Err(error) => eprintln!("未启用：{error}"),
            })
    }

    fn disable(&mut self) {
        if let Some(handle) = self.shortcut.take() {
            handle.unregister();
        }
    }
}
```

- `quick-open` 派发至应用动作，不派发为文档命令。持有句柄期间有效；丢弃、显式注销或退出会释放。希望关闭设置面板后仍可用，应将句柄存到长期存活的共享状态。请求组件销毁时取消未完成的申请。
- 使用 GPUI 单键语法：字母、数字或 `space`，至少含 Ctrl、Alt、平台键之一。`secondary` 在 macOS 表示 Command，在其他平台表示 Ctrl；大写字母隐含 Shift。拒绝无修饰文本键以及内置新建、打开、保存和另存为的主快捷键。不使用键盘监听或模拟按键。
- macOS 使用 Carbon ANSI 键位，Windows 使用 RegisterHotKey，Linux 使用 GlobalShortcuts portal。Linux 每个注册有独立会话；偏好键不保证获准，用户可改键。显示 `handle.trigger()` 返回的描述，检查 `handle.is_active()`。注册最多等待两分钟。重复或系统冲突通常为 `AlreadyExists`，拒绝为 `PermissionDenied`，取消为 `Interrupted`，不支持或失联不能当作成功。

## 登录时启动

`let app = rui::app_identity!();` 后，用 `app.login_status()` 查询。只在用户明确修改偏好时调用 `app.set_launch_at_login(enabled)`。两者返回 `std::io::Result<rui::LoginStatus>`，区分 `Disabled`、`Enabled` 和 `RequiresApproval`。这是本应用登记状态，不保证系统一定启动它。查询不会创建登记或打开系统设置；开发预览、开启调试断言的构建、无法核验的安装和不支持的平台返回错误，不能把错误当成已禁用。

- macOS 13+ 使用 `SMAppService.mainApp`；要求应用包直接安装在 `/Applications` 或用户的 `Applications`，名称、标识和主可执行文件必须与当前应用一致。需要用户批准时不自动重试。
- Windows 仅支持当前用户的普通安装，程序在 Program Files 或用户 LocalAppData 的 Programs 内。安装器需在当前用户 `Software\Microsoft\Windows\CurrentVersion\Uninstall\<identifier>` 写入 `DisplayName`、`InstallLocation`（EXE 所在目录）、`DisplayIcon`（完整 EXE 路径，无序号）三个 REG_SZ。只管理以应用标识为名、值为带引号 EXE 路径的当前用户 Run 项。
- Linux 普通安装使用 XDG Autostart；要求 `/usr`、`/usr/local` 或 `~/.local` 下的 `bin` 与同前缀 `share/applications/<identifier>.desktop` 配对，`Type=Application`、`Name` 与配置一致、`Exec` 指向当前绝对路径且无参数。仅在用户配置目录登记，拒绝沙箱、未经确认的已有项及额外启动参数。没有替沙箱应用申请 Background portal 权限。

## 原生应用菜单

**应用动作**用 `MenuItem::action(label, id)` 和 `Application::on_action`，例如新建窗口或打开设置。`Application::dock_menu` 接收同样的菜单项，可单独使用。`checked(true)` 和 `disabled(true)` 设置动作状态；禁用父级也会阻止子项执行。应用菜单和 Dock 菜单在启动时配置，只有托盘支持运行时替换。

回调中的 `Desktop` 可以 `show`、`hide`、`request_quit`、`request_tray`，也可以用 `open` 或 `open_with` 打开新窗口。同一回调里多次请求显示或隐藏时以最后一次为准。应用动作不依赖当前焦点；保存当前文档应使用下方焦点命令。

在 `Menu::supported()` 为真时调用 `Application::menus`，用 `Menu::new(label).items([...])` 组装菜单。第一组为应用菜单，`MenuItem::hide` 隐藏应用但保留所有窗口，`MenuItem::quit` 在启动完成且没有待开窗口时检查所有窗口的关闭保护；若有阻止项，请求激活相应窗口，而不是退出。应用菜单与可选的状态栏共用退出检查，不拦截系统强退。仅设置应用菜单不会创建状态栏入口。当前只在 macOS 开放，其他平台显式设置非空菜单时 `try_run` 返回 `Unsupported`。

`MenuItem::command(label, Command::Save)` 等命令项沿活动窗口焦点路径，复用容器的 `commands` 与 `onCommand`。首次聚焦前，只有窗口根视图沿组件返回链直接返回的命令容器可以接收菜单命令；不会自动选中第一个嵌套区域或插槽。实际聚焦后，优先使用焦点路径上最近的匹配处理器。手写原生组件委托整个返回视图时用 `scope.returned`；嵌套节点用 `scope.child`。还可放置 `separator()` 和 `submenu(menu)`。未启用的命令不会注册监听。模态和输入法预编辑期间会阻止执行，但系统菜单不保证立即灰显。不会模拟按键，也不会安装全局快捷键。完整用例见[片段库入口](../examples/notes/src/main.rs)。
