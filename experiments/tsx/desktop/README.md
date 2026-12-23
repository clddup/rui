# 四阶段验证：TSX、共享 QuickJS 和原生 GPUI

2026-12-23，macOS / Apple Silicon，分支 `experiment/tsx-quickjs`。这是独立实验工作区，不是默认 SDK。窗口测试使用桌面上的真实窗口，未用离屏渲染。购物车微基准不创建窗口。

## 运行

从实验分支的 `experiments/tsx` 目录执行：

```sh
npm ci --ignore-scripts
cargo run --release --locked --features desktop --bin system-monitor
```

加 `-- --two` 打开两个窗口。普通模式采集全机 CPU 和内存，每秒约两次；没有后台十万条日志采集。列表是 Rust 生成的十万条测试记录。两个窗口共享数据和脚本引擎，各自保留滚动位置、按钮状态和订阅。

## 1. 能确定的依赖在构建时处理，不确定的运行时追踪

[编译器](../compiler/deps.mjs)识别 App 内直接创建的 const reactive 对象及必读字段。简单绑定只需挂载时订阅一次；混合表达式保留确定的边，函数内部、条件分支、别名和动态键仍由[运行时](../src/reactive.js)追踪。每次求值替换动态订阅，同一同步事件的多次写入去重，结果不变不回传。不依赖 Vue、Solid 或 Svelte。QuickJS 仍在运行时执行脚本。

[购物车](../src/App.tsx)的增加、切换包装、重置，6 个绑定。同样的共享引擎实现，2 种策略交替启动，各 8 个进程。每进程预热 2 轮，测 12 轮，每轮 3,000 次操作，先取进程内中位数再取组中位数。挂载一个实例后，再挂载 200 个，用 GC 后的 QuickJS 活跃堆差值估算增量。

| 策略 | 每次事件 | 单实例含引擎 | 每个额外实例 |
|---|---:|---:|---:|
| 全动态 | 10.694 µs | 125,127 B | 4,577 B |
| 编译计划 + 动态补充 | 8.284 µs | 125,333 B | 4,369 B |

事件耗时降低约 22.5%，额外挂载少 208 B，单实例反而多 206 B。不是窗口帧率或进程内存的降幅。[基准入口](../compare/plan.rs) · [本地原始数据](../target/live/plan.csv)

## 2. Rust 导出与推送

[构建生成器](../compiler/bindings.rs)只扫描显式选定的 cart、monitor，生成 QuickJS 注册、字段读取和快照更新代码、[TS 声明](../src/rust.d.ts)。改签名用 `RUI_WRITE_TYPES=1 cargo check --features desktop`，普通构建拒绝过期声明。支持同步标量函数、示例 System 对象最多 64 个公开的 Signal<u32/bool> 字段和只接收 &self 的只读方法；不是任意 Rust 类型的反射。

[后台生产者](feed.rs)只保存最新完整快照和一个唤醒信号。UI 等待约 32 ms 合批，Rust 比较字段，用位掩码找出变更。这适合监控读数，不适合要求逐条送达的消息。Rust [load_level](../src/monitor.rs) 嵌套调用 memory_pressure 也能追踪，因为同步求值期间 Signal::get 记录了实际读取。普通变量、其他线程的任意读取不会自动被发现。切换详情时不再读取的方法会取消相关订阅，另一窗口不受影响。

## 3. 原生更新边界

[Monitor.tsx](Monitor.tsx) 中 CPU、已用内存、序号和运行时间是直接字段，编译为 Rust → GPUI 文本；只有 status() 走 QuickJS 的计算绑定。[桌面编译适配器](../compiler/live.mjs)按 TS 符号识别导入，为动态文本分配稳定的实体，仅对确定宽高且样式允许的文字启用 GPUI 缓存。其余走普通布局。[原生列表](records.rs)显式使用独立缓存，不是对任意组件自动推断尺寸。

同一 Release 程序分别带和不带 `--uncached` 启动 16 秒。驱动窗口按可见性选取，窗口编号不同；只对比都可见、滚动和切换已结束、停在 R-100000 的第 5 到 8 秒。两次均收到 90 批更新，序号文本构建 90 次，进入脚本 6 次。**列表新增构建从 90 次降到 0 次**。两次可见窗口数量不同，不用它们推导缓存的内存收益。计数的是 GPUI Render 调用，不代表没有顶层布局、GPU 绘制或达到了某个 FPS。

[配对检查](../compare/steady.py) · [无缓存](../target/live/control/events.log) · [缓存](../target/live/cached/events.log)

## 4. 真实窗口与持续内存

- 5 分钟压力测试：约 1 kHz 的快照序号，CPU/内存仍约 2 Hz。299,864 次推送合并为 8,987 批，平均约 30 批/秒。两个窗口均有可见和不可见时段，并非全程并排可见。第 150 秒关闭第二窗口，结束时其绑定弱引用已失效。无脚本报错。原生 uniform_list 分 40 次跳转至末行；单次记录的最大范围 12–13 行，不是连续滑过每一行，也不是十万个 JS 对象。
- 用 macOS proc_pid_rusage 每 250 ms 采样进程物理内存（十进制 MB，包含图形内存）。1–149 秒两个窗口存活，中位数 104.11 MB；151–300 秒单窗口 103.78 MB，后半段首尾四分之一中位数分别 103.75、103.78 MB。整个进程峰值 110.95 MB。持续有数值更新，不能当作静止内存；短期平稳不证明无泄漏。
- 以上 5 分钟跑在遮挡优化之前：GPUI 暂停了不可见窗口的绘制，但 JS 还在计算。增加[可见性处理](bindings.rs)后单独跑 36 秒：让第二窗口盖住第一窗口，连续 15 个遮挡采样点 JS 与文字更新计数不变。第 18 秒关闭上层窗口，恢复时合并待处理字段，不回放历史；可见性恢复后的序号与最新快照一致。独立单测检查只补发一次。共享生产者仍在运行。

[真实窗口截图](../target/live/restored.png) · [5 分钟事件](../target/live/sustained/events.log) · [物理内存](../target/live/sustained/memory.csv) · [遮挡复测](../target/live/cover/events.log) · [汇总](../target/live/comparison.txt)

## 复测

macOS 需保持显示器开启。用没用过的目录名，避免覆盖历史记录。窗口脚本只操作自己启动的应用；遮挡测试时让两个实验窗口保持重叠。

```sh
npm run check && npm test
cargo test --locked --features desktop --bin system-monitor
cargo test --locked --bin rui-tsx bridge::
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo fmt --all --check
mkdir -p target/live
cargo build --release --locked --features comparison --bin plan-bench
python3 -B compare/plan.py
cargo build --release --locked --features desktop --bin system-monitor
python3 -B compare/desktop.py new-control 16 --uncached
python3 -B compare/desktop.py new-cached 16
python3 -B compare/steady.py new-control new-cached
python3 -B compare/desktop.py new-cover 36 --cover
python3 -B compare/desktop.py new-sustained 300
python3 -B compare/live_summary.py new-control new-cached new-cover new-sustained
```

本轮通过 13 项编译器/JS 测试及 10 项 Rust 监控测试；购物车入口复跑的 8 项桥接测试与监控测试重叠，不重复计数。严格 Clippy、格式和 TS 类型检查通过。[本地日志](../target/live/final-checks.log)。本地原始数据在忽略的 target/live 目录，不随源码分发。
