# 在事件中打开窗口

用 `Window::try_run` 或 `Application::try_run` 启动一次应用。运行中要打开另一个独立窗口，从 `.rui` 的事件方法返回 `Window::open` 或 `open_with` 创建的 `rui::Task<Self>`；不要再启动事件循环。以下示例假设 `crate::Editor::Props` 有 `guard: rui::CloseGuard` 字段，且实现了 `Clone`。

```rust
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
```

- 根属性实现了 `Default` 时，可以直接返回 `Window::new("编辑器").open(crate::Editor::render, Self::opened)`。`open_with` 每帧克隆传入的属性，可包含 `Rc`，不要求 `Send`。两种方式都沿用启动窗口的挂载、标题、尺寸和最小尺寸设置；尺寸必须是有限正数，否则回调收到 `InvalidInput`，不创建窗口。
- 每次提交都是独立请求，任务由应用在前台执行，不占 `Task::run` 的命名槽，也不受 `Task::cancel(name)` 影响。回调在原事件结束后更新发起组件的状态并触发重绘。如果组件已经卸载，窗口操作仍执行，只跳过回写。只构造、不返回任务不会执行操作。
- `WindowHandle` 可克隆，不持有窗口所有权。`focus` 请求系统激活窗口，不保证系统一定授予焦点。关闭后的句柄调用 `focus` 或 `close` 会收到 `NotFound`。在编辑器里用 `guard.set_blocked(dirty || saving)` 同步未保存状态；标题栏关闭和 `handle.close` 都检查同一份开关，后者被拒绝时返回 `PermissionDenied`，窗口和句柄仍可用。强退、崩溃和进程退出不受此保护。
- Rui 启动的应用在启动成功、所有窗口已关闭且没有待完成的开窗请求时退出。即使最后一个窗口在发起开窗后立即关闭，应用也会等开窗结果；若失败或请求被丢弃且没有其他窗口，仍会退出。嵌入已有 GPUI 应用时，退出策略由宿主负责。
