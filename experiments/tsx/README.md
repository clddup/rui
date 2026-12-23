# JSX / TSX → 原生 Rui 实验

**真实窗口实验**：[系统监控与四阶段测试](desktop/README.md) 使用 macOS 原生 GPUI 窗口、
共享 QuickJS、Rust 推送和十万行虚拟列表。以下购物车是单独的小例子。

这是独立的 Cargo 工作区，不改变 Rui 默认构建或 CLI。应用入口为
[`src/App.tsx`](src/App.tsx)，也可以改名为 `src/App.jsx` 并删去
`unitPrice` 的 `: number` 标注。两个入口只保留一个，不需要写 `.rui`。

在实验分支根目录执行（本轮使用 Node 26 和仓库指定的 Rust 工具链）：

```sh
cd experiments/tsx
npm ci --ignore-scripts
npm run check
npm test
cargo test --locked
cargo run --locked --bin rui-tsx
```

macOS 上运行 `cargo run --locked --example preview`，用 GPUI 离屏渲染并向测试窗口派发点击。
检查 `target/{before,after,gift,reset}.png`：数量从 1 到 2，合计从 ¥25.00 到 ¥50.00，
选择礼品包装不改变金额，重置后恢复初始画面。坐标和断言针对当前示例。

## 执行方式

- 构建时，`compiler/tsx.mjs` 用 TypeScript 检查类型和 JSX 结构，提取静态布局、事件和动态表达式。
  `build.rs` 把布局送入现有 Rui 编译器，生成 Rust；脚本和绑定类型随二进制嵌入。
  运行时不需要 Node、React、WebView 或浏览器 DOM。
- 同一 UI 线程的存活实例共用一个 QuickJS Runtime、Context 和已求值的 App 模块。
  每次挂载单独执行一次 `App()`，返回独立事件闭包，Rust 侧保存该实例的绑定值。
  线程缓存只持有弱引用，最后一个实例卸载时引擎释放。需要响应变化的表达式写在 JSX 绑定里，
  或者让绑定调用读取状态的函数；初始化阶段算出的普通常量不会自动重算。
- `compiler/deps.mjs` 提前提取能确定的字段，其余由 `src/reactive.js` 用 Proxy 记录读取。
  在一个同步事件结束后重算相关绑定，
  只把变化的值传回 Rust。GPUI 渲染读取 Rust 侧缓存，不逐帧调用 JS。
  编译器将 `import { reactive } from "rui"` 转换为每次挂载独立注入的函数。
  依赖表、脏标记和求值中的绑定均按实例隔离；订阅表只保存数字下标。
  这不等于 GPUI 只重绘变化的区域。
- `import { total } from "rust:cart"` 调用 `src/cart.rs` 中的普通函数。
  `compiler/bindings.rs` 从显式选择的 Rust 模块生成注册代码和 `src/rust.d.ts`；
  不能直接导入任意 Rust 文件。改签名后运行 `RUI_WRITE_TYPES=1 cargo check --features desktop`。

购物车仅验证单个静态组件、`div`、`text`、Kit `Button`、静态 class、动态文字、禁用状态和同步点击。
仅支持扁平的标量状态，不支持动态节点树、异步任务或通用 npm 依赖。
只用于同一个可信应用。不要在模块顶层调用 reactive；请在 App 内创建实例状态。
普通模块变量、全局对象和 8 MiB 脚本堆上限仍由同一线程上的实例共享。
每次调用设置 100 ms 的 QuickJS 中断期限；这不限制外部 Rust 函数运行时间。
异常与超时不应阻断其他正常实例，但耗尽共享堆或篡改全局对象可能影响所有窗口。
这不是安全沙箱。

## 和 Rust State 对照（可选，macOS）

`comparison` 仅用于实验。它增加了一个手写的 [Native.rui](compare/Native.rui)
对照组，和 TSX 版共用窗口、Rui Kit、金额函数、尺寸、样式和 Release 参数。
普通 TSX 应用不需要这份文件。两版在同一 Cargo 包中编译，不能据此比较编译耗时。

从当前目录执行，先完成所有编译再测量。以下假定使用默认 target 目录。
Python 3.10+ 只用于采样和统计。窗口测试会交替弹出并关闭两版的测试窗口。

```sh
cargo test --locked --features comparison --bins
cargo build --locked --release --features comparison --bin cart-native --bin cart-script --bin cart-model
cargo build --locked --release --features comparison --example cart-frames
bin="${CARGO_TARGET_DIR:-target}/release"
"$bin/examples/cart-frames"
"$bin/cart-model" > target/shared/model.csv
python3 -B compare/instances.py
python3 compare/windows.py 1 4    # 预热，不纳入统计
python3 compare/windows.py 6 5
python3 compare/stats.py
wc -c "$bin/cart-native" "$bin/cart-script"
```

- [窗口采样](compare/windows.py)：每组两个独立进程，每组交替启动顺序。从创建子进程到首次
  生成元素树打印标记为止，不是显示器出图。每 25 ms 左右读取 macOS 的
  `ri_phys_footprint`，单位十进制 MB；取首秒最大值和第 4–5 秒中位数。不是长期最低值。
- [交互](compare/frames.rs)：同一进程一份 Rust 对照和两份 TSX 根组件，使用 GPUI 离屏窗口。
  Metal 回读四个状态并断言像素相同，同时验证操作第一个 TSX 窗口不会改变第二个窗口。
  第二个 TSX 窗口不参与点击计时。
  先预热两轮，再交替先后顺序测 20 轮，每轮每版重复 25 次「增加、礼品包装、重置」。
  从派发鼠标按下和抬起到处理任务和执行一次 GPUI draw，**不含** GPU 回读、合成和显示器延迟。
- [模型](compare/model.rs)：仅执行事件与准备六个绑定值，不创建窗口。两轮预热后取 30 轮、
  每轮 3,000 次更新的平均耗时的中位数。模型独立测量，不能从点击时间中直接相减。
- [实例](compare/instances.py)：每版 6 个独立进程，进程内分批保留 1、10、50、100 个模型；
  相对零实例时的物理内存增量。Rust 对照预分配了小型状态数组，增量可能小于采样粒度。
  每个模型是一份带状态的购物车脚本，**不是**单个按钮或单个 GPUI 元素。
  同一进程的脚本模型在同一线程上共用引擎。若保存了此前独立引擎的 cart-model 二进制，
  用 `python3 -B compare/instances.py /path/to/previous/cart-model` 替代上面的实例命令，
  可交替启动两版和 Rust 对照，统计 100 个实例的内存与创建时间。每个实例批次的 ns 列只计新增实例，
  统计时累计各批，不含打印和采样等待。

单独复测更长的空闲窗口可运行 `python3 compare/windows.py 1 15`；
超过或等于 10 秒的采样写入 `long-1.csv`，并在最后额外获取每个测试进程的系统 footprint 分类。此轮不合入六组统计。

## 万行滚动基准（macOS，实验专用）

```sh
cargo build --release --locked --features scroll-probe --example scroll-probe
python3 -B compare/scroll_bench.py release
python3 -B compare/scroll_bench.py verify
# 只读重算统计，不运行窗口
python3 -B compare/scroll_bench.py release --stats
```

每次使用新的结果目录名，输出在 `target/scroll/<名称>/`，不会覆盖旧样本。
依赖上面的 Node 开发环境和 Python 3.10+。只用 GPUI 离屏窗口，不读写桌面。

[TSX](compare/scroll/App.tsx) 通过[实验适配器](compare/scroll/compiler.mjs)
把 Records 映射到与 [Rust 控制组](compare/scroll/Native.rui) 相同的 Kit Table。
快照在 Rust 中生成一次，组件重绘只克隆引用。滚动由 GPUI 处理；
TSX 实例读取缓存的选中值，选择事件才携带行 ID 回到 JS。
这不是通用 JSX 列表语法或在 JS 内创建一万份独立组件的测试。
`scroll-probe` 启用 Kit 的 `range-probe` 计数器，默认关闭。

[测试程序](compare/scroll/main.rs) 对每次滚动检查实际请求区间、行构建次数、脚本调用次数；
[驱动](compare/scroll_bench.py) 检查首屏、中途、末页、选中最后一行的 PNG 一致并验证覆盖所有行。
每种条件 4 个独立进程，交替顺序。每进程 64 次预热，随后 320 次半行滚动；
万行组每页 16 条，连续 624 页遍历至末尾，回到顶部再来一遍。
100 行组以往返滚动维持相近的事件数，不做严格的逐帧内容比较。
另有 100 次逐页滚动包含 Metal 同步回读，最后从顶部一步跳到末行并点击。
`frames.csv` 各列：阶段、阶段内序号、纳秒、可见起点、终点（不含）、实际构建数、其中单行测量数。
普通滚动的计时覆盖输入派发、GPUI 布局与场景生成，不含显示器呈现；Metal 段另含离屏绘制与同步回读，不含 PNG 编码。
`memory.csv` 用 macOS 进程 physical footprint（十进制 MB），包括离屏渲染临时资源。

跑完两轮后执行 `python3 compare/scroll_summary.py`，合并原始事件再算分位数。

### 与独立 GPUI 对照

`compare/gpui` 是独立 Cargo 工作区，仅直接依赖 gpui 和 gpui_platform。
`gpui` 是手写 GPUI；`native` 是 Rust State + Rui Kit；`script` 是 TSX + 共享 QuickJS + Rui Kit。
三个入口编译同一份 `compare/scroll/driver.rs`，表格均保留键索引、点击选择、悬停、
键盘导航、行列语义、固定表头、可见区计数和相同的样式。

在当前目录执行，两个工作区必须使用相同的目标目录，以便采样脚本定位二进制：

```sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build --release --locked --features scroll-probe --example scroll-probe
cargo build --release --locked --manifest-path compare/gpui/Cargo.toml
python3 -B compare/scroll_bench.py direct --gpui
python3 compare/scroll_summary.py direct
```

以 10,000 行为样本，六组各自使用三种实现的不同启动顺序，覆盖所有排列。每个进程独立启动；
累积每种实现 1,920 次半行滚动、7,488 次翻页、600 次 Metal 离屏回读。每组比较四个检查点的 PNG。
普通组计时不含 GPU 提交与显示。Rui 两个入口使用同一实验二进制，独立 GPUI 是不同二进制，
不能用其文件大小差来推断产品包体。比较结果包含表格实现、根视图和渲染方式的差异，并非单个 API 的开销。

### 四组万行数据、行组件和操作对照

沿用上面的两个 Release 构建命令，再运行（输出目录名须未使用）：

```sh
python3 -B compare/records_bench.py balanced
python3 -B compare/records_summary.py balanced
```

[测试口径、结果与局限](compare/records/README.md)。第四组另外编译一个实验用的
[动态行组件](compare/records/Rows.tsx)，并在同一个 QuickJS 里管理数据。
这没有放宽默认编译器的静态 JSX 限制，也没有给通用 `reactive()` 增加数组支持。
