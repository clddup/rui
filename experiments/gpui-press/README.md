# GPUI 0.3.0：点击失效范围实验

本目录不参与 Rui 构建。补丁针对仓库锁定的 GPUI 0.3.0（上游源码版本 `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9`，Apache-2.0）。没有替换用户的 Cargo 缓存，也不要求业务组件改写事件。

## 两个独立的原因

1. [按压补丁](press.patch)：`Div` 在五处为待处理点击、按下和释放调用 `Window::refresh`。这会让所有缓存视图跳过回放。改成在注册监听时记住所属视图，事件发生时将其及祖先标脏，再安排一帧。没有调用 `cx.notify`，不会为单纯的按压合成数据变更通知。没有可靠的归属、视图重复挂载或辅助功能激活时退回全窗。
2. [焦点补丁](focus.patch)：即使只改上述五处，鼠标切换按钮时自动转移焦点仍会请求全窗刷新。第二步只对 Div 的鼠标获焦做实验，记录缓存视图在构建、预绘制、绘制时是否读过焦点，回放前校验焦点版本。缓存父级重建时仍会重建其子树。含延迟绘制的窗口回退全窗；原生视图、输入处理器、组合键等待等情况不采用选择性焦点更新。保留主动调用的 `refresh()`、程序化聚焦、失焦、输入模态切换和拖放的原有全窗路径。

## 可复现步骤

在已提交本实验的仓库根目录执行。需要本机已缓存锁定依赖、Git、Bash、tar、Python 3 和 Rust。脚本从 HEAD 导出临时工作区，将依赖和补丁放在 `dist/`，只更新副本的清单和锁文件。下方示例使用两个独立的构建目录；不会自动打开窗口。

```sh
press=$(bash experiments/gpui-press/prepare.sh press)
focus=$(bash experiments/gpui-press/prepare.sh focus)
for project in . "$press" "$focus"; do
  (cd "$project" && cargo build --locked --offline --release -p rui-core-probe --example cache_input)
done
for project in . "$press" "$focus"; do
  for mode in click button switch template publish; do
    "$project/target/release/examples/cache_input" "$mode"
  done
done
cargo run --locked --offline -p rui-core-probe --example press_scope -- stock
cd "$focus"
cargo run --locked --offline -p rui-core-probe --example press_scope -- local
cargo run --locked --offline -p rui-core-probe --features binding-probe --example cache_input -- switch
cargo test --locked --offline -p rui-core-probe -p rui -p rui-consumer-tests -p rui-kit \
  --features rui-core-probe/binding-probe,rui-consumer-tests/binding-probe
```

在上述 `$focus` 工作区的空闲桌面运行 `cargo run --locked --offline --release -p rui-core-probe --example click_window -- local-button`。不带 `-- local-button` 测普通容器。使用 GPUI 注入事件，不测系统输入和屏幕呈现延迟。只认可 `visible_active_focused_and_counts=true` 的完整轮次。

## 结果与限制

2026-12-25，Apple M3，macOS，工作区 Release。无 Kit 的 [Rui 模板按键](../../tests/core/src/ButtonTarget.rui)与[输入探针](../../tests/core/examples/cache_input.rs)，64 个保留行，仅首行的值变化。三版的六种运行顺序各跑两轮，每版每场景 12 个独立进程，每进程预热 30 次、测 300 次。每次校验新值。下表是每进程的行构建总数，以及各进程 P50 的中位数（µs，模拟输入到 CPU paint 回调）。两组 Release 数据都保留了负载波动大的进程；构建数全部一致，时间只作参考。

| 入口 | 原版 GPUI | 仅按压 | 按压 + 焦点 |
|---|---:|---:|---:|
| 原生 GPUI Div | 38,400 / 827 | 600 / 317.5 | 600 / 319 |
| 重复点击同一按钮 | 38,400 / 831 | 600 / 331 | 600 / 335.5 |
| 交替点击两个按钮 | 38,400 / 816 | 19,500 / 723.5 | 600 / 334.5 |
| Rui 普通容器 | 300 / 145 | 300 / 145.5 | 300 / 147 |
| 直接发布 Store | 300 / 142.5 | 300 / 143 | 300 / 145 |

按钮仍有按下和松开两帧，每轮 600 次根构建。上一帧变化的行绕过了回放，下一帧可能需要重新建立缓存。另开 Debug 计数检查按钮焦点是否按预期保持或交替；两种按钮测试的最终版均为 37,800 次回放、300 次回放未命中、300 次因输入变化绕过。未把 Debug 耗时计入表格。

[原生缓存反例](../../tests/core/examples/press_scope.rs)检查按压颜色、外部释放、键盘按下后切焦点、显式刷新、无关兄弟在 render 和嵌套 paint 阶段读取焦点，以及没有额外的行通知。无依赖兄弟的构建从 12 次降到 0。实验版 Rui、独立消费者、Kit 及核心探针回归共 290 项通过，8 项忽略。

macOS Release 可见窗口用已聚焦按钮和普通容器各跑通过一次完整的 11 步，包括外部松开、行高改变、卸载和重挂。但连续复测出现额外绘制，加严的探针在按钮 `step=4` 记录 `ready=false expected=1 rendered=2`，没有通过。进一步拆分状态后，Debug 在同一步记录 `ready=Err("inactive")`：窗口已失去激活，不能归因于按钮本身；尚未定位谁改变了前台窗口。不合并中断轮次，不宣称实窗已稳定通过。探针现在在退出应用前返回失败码，避免 macOS 的退出路径掩盖错误。

**不能据此替换正式依赖。** 焦点读取计数不是通用依赖图。自定义视图可能隐式依赖指针位置、修饰键、其他命中区域或跨窗口数据。还要覆盖跨窗口、系统输入法、辅助技术、嵌套延迟绘制和跨平台后端，并与上游核对缓存契约。优先独立评估按压补丁，不能删除 `!window.refreshing` 或强制回放所有缓存。
