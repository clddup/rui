# 受控输入与编辑会话实验

配合[表单设计评估](../../docs/field-binding-design.md)，以 `main@9de66ce` 的单项 `#each` 为基线。当前实验需使用包含 `#key` 的编译器和运行时。独立 Cargo 工作区，界面使用 Rui 组件与 Kit TextField。Rust 测试通过 GPUI 测试窗口驱动预编辑、确认和整段替换。

## 复测

从仓库根目录运行。首次运行可先复制根锁文件作为依赖版本起点，Cargo 会为本实验单独更新本地锁文件。

```powershell
if (!(Test-Path experiments/form-state/Cargo.lock)) {
    Copy-Item -LiteralPath Cargo.lock -Destination experiments/form-state/Cargo.lock
}
cargo test --manifest-path experiments/form-state/Cargo.toml --lib -- --nocapture --test-threads=1
```

只看未换键对照组可运行 `cargo test --manifest-path experiments/form-state/Cargo.toml --lib observed_unkeyed -- --nocapture`。

## 解读

[Retarget](src/Retarget.rui) 让两条记录共享相同的初始空文本。测试在记录 1 发起拼音 `ni`，等它进入预编辑，再更换目标或触发外部刷新。如果当前编辑器仍在组词，就向它确认“你”。[测试代码](src/lib.rs) 对比切换前后的实体并记录回调。回调只记录请求，父级没有保存新文本，所以最终显示为空与回调收到文本可以同时出现。

- `replaced` 表示新旧编辑器是否为不同实例。`composing` 是切换后、确认前的预编辑状态。`edits` 是实际收到的记录 ID 和文本。`displayed` 是处理结束后读取的显示值。
- 所有换键组词场景分别用 `#key` 和单项 `#each` 执行，逐项比较编辑器实例是否变化、预编辑状态、事件和显示值。未换键场景作为对照。
- [Session](src/Session.rui) 在测试窗口中保留真实输入与提交回调。切换后重绘前、回到同 ID 的新会话、锁定时都验证旧操作无效。测试只记录提交目标与内容，未接入存储后端。
- 六项验证保持与取消的边界，涵盖标签刷新、外部改值、换记录、重用 ID、新会话切回原 ID，以及 [Decline](src/Decline.rui) 在等值投影下拒绝输入。
- 三项以 `observed_` 开头的用例记录当前风险。未换键时记录 2 收到了旧组词。同一轮切回记录 1 时中间状态可被合并。两个写入者利用旧快照先后发布完整配置时，第一次修改被覆盖。最后一项只对 Store 做顺序交错测试，没有启动两个系统窗口。

观察用例通过表示复现了基线行为。如果将来变更了处理规则，需要复核这些预期。测试没有模拟真实操作系统如何把迟到的 IME 消息路由到已失焦的编辑器，也没有测系统候选框、跨屏位置、真实数据库或网络并发。

## 文本移交

[Transfer](src/Transfer.rui) 分别把同一份状态通过显式 clone 和字段路径交给 [EditorProbe](src/EditorProbe.rui)。后者分别用 `value` 和 `ownedValue` 交给同一个内置 textarea。运行 `cargo test --locked --manifest-path experiments/form-state/Cargo.toml --lib transfers:: -- --nocapture` 可查看两组计数。

[计数器](src/transfers.rs) 仅在测试程序启用。状态初始化后开始，在子组件收到属性和构建完编辑器后分别读数，按最后一轮构建统计。只数当前线程上请求大小恰好等于输入字节数的分配，不统计重分配、其他容量的缓冲区或后续输入事件。选用 127 和 65,537 字节减少与常用容量重合的机会。相同大小的无关分配也可能计入，因此重点检查同一负载的前后差值。
